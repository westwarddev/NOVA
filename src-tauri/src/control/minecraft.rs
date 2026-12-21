//! Game control for Minecraft: Java Edition (1.13, the first game). NOVA plays with the
//! normal keyboard and mouse, like a person at the PC: no mods, no reading the game's
//! memory, nothing a server could tell apart from a player. That is also why it works
//! on the user's own multiplayer servers with friends.
//!
//! To turn by an exact angle NOVA reads the player's own settings from options.txt
//! (mouse sensitivity, field of view, inverted mouse, key bindings): Minecraft turns
//! the camera by `counts × (0.6·s + 0.2)³ × 8 × 0.15` degrees, so a quarter turn is a
//! known number of mouse counts. Aiming at a point in the picture uses the field of view.
//!
//! Every step checks that Minecraft is still in front and that the user hasn't taken
//! over (control::input); holding keys is capped at a few seconds per step.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::input::{self, Button, Key};

/// The longest a step may hold a key or button.
pub const MAX_HOLD_SECONDS: f64 = 10.0;
/// Steps per call; more need another look at the game in between.
pub const MAX_STEPS: usize = 12;
/// Game pictures are smaller than screenshots: a task looks dozens of times, and aiming
/// at a tree trunk doesn't need more.
pub const GAME_PICTURE_EDGE: u32 = 1024;

/// A key binding from options.txt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    Key(Key),
    Mouse(Button),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// 0.0–1.0; 0.5 is Minecraft's 100 %.
    pub sensitivity: f64,
    /// Vertical field of view in degrees.
    pub fov: f64,
    pub invert_y: bool,
    pub raw_input: bool,
    pub bindings: HashMap<String, Binding>,
    /// Bindings NOVA couldn't map (unusual keys): the step says so instead of guessing.
    pub unknown: Vec<String>,
    /// Whether options.txt was found; otherwise Minecraft's defaults.
    pub from_file: bool,
}

/// GLFW key names (as options.txt writes them) → scan codes of that key position.
/// GLFW names keys by their place on a US keyboard, which is also what scan codes are,
/// so this holds for German keyboards too.
fn scan_code(name: &str) -> Option<Key> {
    let key = |scan: u16| Some(Key { scan, extended: false });
    let ext = |scan: u16| Some(Key { scan, extended: true });
    let letters = "qwertyuiop";
    if let Some(i) = name.len().eq(&1).then(|| letters.find(name)).flatten() {
        return key(0x10 + i as u16);
    }
    if let Some(i) = name.len().eq(&1).then(|| "asdfghjkl".find(name)).flatten() {
        return key(0x1E + i as u16);
    }
    if let Some(i) = name.len().eq(&1).then(|| "zxcvbnm".find(name)).flatten() {
        return key(0x2C + i as u16);
    }
    if let Some(i) = name.len().eq(&1).then(|| "1234567890".find(name)).flatten() {
        return key(0x02 + i as u16);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return match n {
            1..=10 => key(0x3A + n),
            11 => key(0x57),
            12 => key(0x58),
            _ => None,
        };
    }
    match name {
        "space" => key(0x39),
        "left.shift" => key(0x2A),
        "right.shift" => key(0x36),
        "left.control" => key(0x1D),
        "right.control" => ext(0x1D),
        "left.alt" => key(0x38),
        "right.alt" => ext(0x38),
        "tab" => key(0x0F),
        "escape" => key(0x01),
        "enter" => key(0x1C),
        "backspace" => key(0x0E),
        "caps.lock" => key(0x3A),
        "grave.accent" => key(0x29),
        "minus" => key(0x0C),
        "equal" => key(0x0D),
        "left.bracket" => key(0x1A),
        "right.bracket" => key(0x1B),
        "semicolon" => key(0x27),
        "apostrophe" => key(0x28),
        "backslash" => key(0x2B),
        "comma" => key(0x33),
        "period" => key(0x34),
        "slash" => key(0x35),
        "up" => ext(0x48),
        "down" => ext(0x50),
        "left" => ext(0x4B),
        "right" => ext(0x4D),
        "insert" => ext(0x52),
        "delete" => ext(0x53),
        "home" => ext(0x47),
        "end" => ext(0x4F),
        "page.up" => ext(0x49),
        "page.down" => ext(0x51),
        _ => None,
    }
}

fn binding(value: &str) -> Option<Binding> {
    if let Some(name) = value.strip_prefix("key.keyboard.") {
        return scan_code(name).map(Binding::Key);
    }
    match value {
        "key.mouse.left" => Some(Binding::Mouse(Button::Left)),
        "key.mouse.right" => Some(Binding::Mouse(Button::Right)),
        "key.mouse.middle" => Some(Binding::Mouse(Button::Middle)),
        _ => None,
    }
}

/// What NOVA uses, with Minecraft's defaults.
const DEFAULTS: &[(&str, &str)] = &[
    ("forward", "key.keyboard.w"),
    ("left", "key.keyboard.a"),
    ("back", "key.keyboard.s"),
    ("right", "key.keyboard.d"),
    ("jump", "key.keyboard.space"),
    ("sneak", "key.keyboard.left.shift"),
    ("sprint", "key.keyboard.left.control"),
    ("inventory", "key.keyboard.e"),
    ("drop", "key.keyboard.q"),
    ("swapOffhand", "key.keyboard.f"),
    ("attack", "key.mouse.left"),
    ("use", "key.mouse.right"),
    ("hotbar.1", "key.keyboard.1"),
    ("hotbar.2", "key.keyboard.2"),
    ("hotbar.3", "key.keyboard.3"),
    ("hotbar.4", "key.keyboard.4"),
    ("hotbar.5", "key.keyboard.5"),
    ("hotbar.6", "key.keyboard.6"),
    ("hotbar.7", "key.keyboard.7"),
    ("hotbar.8", "key.keyboard.8"),
    ("hotbar.9", "key.keyboard.9"),
];

/// Reads options.txt (`key:value` lines).
pub fn parse_options(text: Option<&str>) -> Options {
    let values: HashMap<&str, &str> = text.unwrap_or("").lines().filter_map(|line| line.split_once(':')).map(|(k, v)| (k.trim(), v.trim())).collect();
    let number = |key: &str, default: f64| values.get(key).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(default);
    let flag = |key: &str, default: bool| values.get(key).map_or(default, |v| *v == "true");
    let mut bindings = HashMap::new();
    let mut unknown = Vec::new();
    for (action, default) in DEFAULTS {
        let raw = values.get(format!("key_key.{action}").as_str()).copied().unwrap_or(default);
        match binding(raw).or_else(|| binding(default).filter(|_| raw == "key.keyboard.unknown")) {
            Some(b) => {
                bindings.insert(action.to_string(), b);
            }
            None => unknown.push(format!("{action} ({raw})")),
        }
    }
    // options.txt stores the field of view as -1…1 for 30°…110° (0 = 70°).
    let fov_setting = number("fov", 0.0).clamp(-1.0, 1.0);
    Options { sensitivity: number("mouseSensitivity", 0.5).clamp(0.0, 1.0), fov: 70.0 + fov_setting * 40.0, invert_y: flag("invertYMouse", false), raw_input: flag("rawMouseInput", true), bindings, unknown, from_file: text.is_some() }
}

/// The running game's options.txt (Modrinth, Prism, CurseForge or the Minecraft Launcher),
/// else the most recently used one. 1.13.0 only looked in .minecraft, which Modrinth doesn't use.
pub fn options_path() -> Option<PathBuf> {
    super::bridge::options_file()
}

pub fn load_options() -> Options {
    let text = options_path().and_then(|path| std::fs::read_to_string(path).ok());
    parse_options(text.as_deref())
}

impl Options {
    /// Degrees the camera turns per mouse count.
    pub fn degrees_per_count(&self) -> f64 {
        let d = self.sensitivity * 0.6 + 0.2;
        d * d * d * 8.0 * 0.15
    }

    /// Mouse counts for a turn (positive = right) and a tilt (positive = up).
    pub fn counts(&self, right: f64, up: f64) -> (i32, i32) {
        let per = self.degrees_per_count().max(1e-6);
        let dy = -up / per * if self.invert_y { -1.0 } else { 1.0 };
        ((right / per).round() as i32, dy.round() as i32)
    }

    /// The turn and tilt that put the crosshair (the picture's center) on a point,
    /// `dx`, `dy` pixels from the center of a picture `height` pixels high.
    pub fn angles_to(&self, dx: f64, dy: f64, height: f64) -> (f64, f64) {
        let half = (height / 2.0).max(1.0);
        let tan = (self.fov.to_radians() / 2.0).tan();
        ((dx / half * tan).atan().to_degrees(), -(dy / half * tan).atan().to_degrees())
    }

    fn get(&self, action: &str) -> Result<Binding, String> {
        self.bindings.get(action).copied().ok_or_else(|| format!("NOVA can't use the key bound to “{action}” in Minecraft's controls. Bind it to a normal key."))
    }
}

/// One thing to do in the game.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Walk { direction: String, seconds: f64, sprint: bool, jump: bool },
    Turn { degrees: f64 },
    Look { degrees: f64 },
    /// Turn the crosshair onto a point of the last game picture.
    Aim { x: f64, y: f64 },
    /// Hold attack: breaks a block (wood, stone) or hits.
    Attack { seconds: f64 },
    /// Use or place (tap, or hold to eat or draw a bow).
    Use { seconds: f64 },
    Jump,
    Sneak { seconds: f64 },
    Hotbar { slot: u8 },
    Inventory,
    Drop,
    /// Esc: closes a menu or the inventory.
    Close,
    Wait { seconds: f64 },
}

fn seconds(value: &Value, default: f64, max: f64) -> f64 {
    value["seconds"].as_f64().filter(|s| s.is_finite()).unwrap_or(default).clamp(0.05, max)
}

pub fn parse_step(value: &Value) -> Result<Step, String> {
    let action = value["action"].as_str().ok_or("Jeder Schritt braucht eine action")?;
    Ok(match action {
        "walk" => {
            let direction = value["direction"].as_str().unwrap_or("forward").to_string();
            if !["forward", "back", "left", "right"].contains(&direction.as_str()) {
                return Err(format!("walk kennt „{direction}“ nicht: Wähle forward, back, left oder right"));
            }
            Step::Walk { direction, seconds: seconds(value, 1.0, MAX_HOLD_SECONDS), sprint: value["sprint"].as_bool().unwrap_or(false), jump: value["jump"].as_bool().unwrap_or(false) }
        }
        "turn" => Step::Turn { degrees: value["degrees"].as_f64().filter(|d| d.is_finite()).ok_or("turn braucht degrees (positiv = rechts)")?.clamp(-360.0, 360.0) },
        "look" => Step::Look { degrees: value["degrees"].as_f64().filter(|d| d.is_finite()).ok_or("look braucht degrees (positiv = hoch)")?.clamp(-180.0, 180.0) },
        "aim" => Step::Aim { x: value["x"].as_f64().ok_or("aim braucht x und y im letzten Spielbild")?, y: value["y"].as_f64().ok_or("aim braucht x und y im letzten Spielbild")? },
        "attack" | "mine" => Step::Attack { seconds: seconds(value, 0.2, MAX_HOLD_SECONDS) },
        "use" => Step::Use { seconds: seconds(value, 0.1, MAX_HOLD_SECONDS) },
        "jump" => Step::Jump,
        "sneak" => Step::Sneak { seconds: seconds(value, 1.0, MAX_HOLD_SECONDS) },
        "hotbar" => {
            let slot = value["slot"].as_u64().filter(|s| (1..=9).contains(s)).ok_or("hotbar braucht einen Platz (slot) von 1 bis 9")?;
            Step::Hotbar { slot: slot as u8 }
        }
        "inventory" => Step::Inventory,
        "drop" => Step::Drop,
        "close" | "escape" => Step::Close,
        "wait" => Step::Wait { seconds: seconds(value, 0.5, 5.0) },
        other => return Err(format!("Den Spielschritt „{other}“ gibt es nicht")),
    })
}

/// The Minecraft window: (window handle, title). Java Edition only.
pub fn find_window() -> Result<(isize, String, bool), String> {
    let windows = crate::agent::pc::windows();
    let java = windows.iter().find(|w| matches!(w.process.as_str(), "javaw" | "java") && w.title.starts_with("Minecraft"));
    if let Some(w) = java {
        return Ok((w.hwnd, w.title.clone(), w.foreground));
    }
    if windows.iter().any(|w| w.process.starts_with("minecraft.windows") || w.process == "minecraft") {
        return Err("Das ist die Minecraft Bedrock Edition. NOVA steuert bisher nur Minecraft: Java Edition, denn Bedrock funktioniert anders.".into());
    }
    Err("Minecraft (Java Edition) ist nicht offen. Starte es und geh in eine Welt.".into())
}

/// What the last game picture showed: its geometry and the window it came from.
static LAST_VIEW: std::sync::Mutex<Option<(crate::capture::Geometry, isize)>> = std::sync::Mutex::new(None);

fn lock_view() -> std::sync::MutexGuard<'static, Option<(crate::capture::Geometry, isize)>> {
    LAST_VIEW.lock().unwrap_or_else(|e| e.into_inner())
}

fn in_front(hwnd: isize) -> Result<(), String> {
    if input::foreground() == Some(hwnd) {
        Ok(())
    } else {
        input::release_all();
        Err("Minecraft ist nicht mehr vorn, darum hat NOVA aufgehört. Es geht erst weiter, wenn du es sagst.".into())
    }
}

fn press(binding: Binding, duration: Duration) -> Result<(), String> {
    match binding {
        Binding::Key(key) => input::hold_keys(&[key], duration),
        Binding::Mouse(button) => input::hold_button(button, duration),
    }
}

fn hold_together(bindings: &[Binding], duration: Duration) -> Result<(), String> {
    let keys: Vec<Key> = bindings.iter().filter_map(|b| if let Binding::Key(k) = b { Some(*k) } else { None }).collect();
    let buttons: Vec<Button> = bindings.iter().filter_map(|b| if let Binding::Mouse(m) = b { Some(*m) } else { None }).collect();
    for button in &buttons {
        input::press(*button, true)?;
    }
    let result = input::hold_keys(&keys, duration);
    for button in &buttons {
        let _ = input::press(*button, false);
    }
    result
}

/// Turns the camera (degrees; positive = right / up).
fn turn(options: &Options, right: f64, up: f64) -> Result<(), String> {
    let (dx, dy) = options.counts(right, up);
    // About a quarter turn per 0.3 s: fast, but the user can follow it.
    let duration = Duration::from_millis((120.0 + right.abs().max(up.abs()) * 2.5).min(900.0) as u64);
    input::move_relative(dx, dy, duration)
}

/// Runs the steps in the game and says what happened.
pub fn run(steps: &[Step], options: &Options, hwnd: isize) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    for step in steps {
        in_front(hwnd)?;
        input::check()?;
        let said = match step {
            Step::Walk { direction, seconds, sprint, jump } => {
                let mut keys = vec![options.get(direction)?];
                if *sprint {
                    keys.push(options.get("sprint")?);
                }
                if *jump {
                    keys.push(options.get("jump")?);
                }
                hold_together(&keys, Duration::from_secs_f64(*seconds))?;
                format!("walked {direction} for {seconds:.1} s{}{}", if *sprint { ", sprinting" } else { "" }, if *jump { ", jumping" } else { "" })
            }
            Step::Turn { degrees } => {
                turn(options, *degrees, 0.0)?;
                format!("turned {:.0}° {}", degrees.abs(), if *degrees >= 0.0 { "right" } else { "left" })
            }
            Step::Look { degrees } => {
                turn(options, 0.0, *degrees)?;
                format!("looked {:.0}° {}", degrees.abs(), if *degrees >= 0.0 { "up" } else { "down" })
            }
            Step::Aim { x, y } => {
                let (geometry, from) = lock_view().ok_or("Erst ein Spielbild machen (view), dann auf einen Punkt darin zielen.")?;
                if from != hwnd {
                    return Err("Das letzte Spielbild ist von einem anderen Fenster. Mach mit view ein neues.".into());
                }
                let (sx, sy) = geometry.to_screen(*x, *y).ok_or("Dieser Punkt liegt nicht im letzten Spielbild")?;
                let (cx, cy) = (geometry.x as f64 + geometry.width as f64 / 2.0, geometry.y as f64 + geometry.height as f64 / 2.0);
                let (right, up) = options.angles_to(sx as f64 - cx, sy as f64 - cy, geometry.height as f64);
                turn(options, right, up)?;
                format!("aimed at ({x:.0}, {y:.0}): {right:.0}° {} and {up:.0}° {}", if right >= 0.0 { "right" } else { "left" }, if up >= 0.0 { "up" } else { "down" })
            }
            Step::Attack { seconds } => {
                press(options.get("attack")?, Duration::from_secs_f64(*seconds))?;
                format!("held attack for {seconds:.1} s")
            }
            Step::Use { seconds } => {
                press(options.get("use")?, Duration::from_secs_f64(*seconds))?;
                "used".to_string()
            }
            Step::Jump => {
                press(options.get("jump")?, Duration::from_millis(80))?;
                "jumped".to_string()
            }
            Step::Sneak { seconds } => {
                press(options.get("sneak")?, Duration::from_secs_f64(*seconds))?;
                format!("sneaked for {seconds:.1} s")
            }
            Step::Hotbar { slot } => {
                press(options.get(&format!("hotbar.{slot}"))?, Duration::from_millis(60))?;
                format!("picked hotbar slot {slot}")
            }
            Step::Inventory => {
                press(options.get("inventory")?, Duration::from_millis(60))?;
                "opened/closed the inventory".to_string()
            }
            Step::Drop => {
                press(options.get("drop")?, Duration::from_millis(60))?;
                "dropped the held item".to_string()
            }
            Step::Close => {
                input::tap(Key { scan: 0x01, extended: false })?;
                "pressed Esc".to_string()
            }
            Step::Wait { seconds } => {
                input::pause(Duration::from_secs_f64(*seconds))?;
                format!("waited {seconds:.1} s")
            }
        };
        done.push(said);
    }
    Ok(done)
}

/// A picture of the game (its client area, as on screen).
pub fn view<R: tauri::Runtime>(app: &tauri::AppHandle<R>, hwnd: isize) -> Result<crate::capture::Screenshot, String> {
    let (x, y, w, h) = input::client_rect(hwnd).ok_or("Das Fenster von Minecraft ist nicht zu finden")?;
    if w <= 0 || h <= 0 {
        return Err("Das Fenster von Minecraft ist minimiert".into());
    }
    let shot = crate::capture::capture_area(app, x, y, w, h, "Minecraft", GAME_PICTURE_EDGE)?;
    *lock_view() = Some((shot.geometry, hwnd));
    Ok(shot)
}

/// Notes about the setup, in German: the settings page shows them and the model reads them.
pub fn bindings_summary(options: &Options) -> String {
    let mut notes = Vec::new();
    if !options.from_file {
        notes.push("options.txt nicht gefunden: Standardtasten und -empfindlichkeit angenommen".to_string());
    }
    if !options.raw_input {
        notes.push("„Raw Input“ ist in Minecraft aus, Drehungen sind dadurch ungenauer".to_string());
    }
    if !options.unknown.is_empty() {
        notes.push(format!("Tasten, die NOVA nicht drücken kann: {}", options.unknown.join(", ")));
    }
    notes.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONS: &str = "version:3955\nmouseSensitivity:0.5\nfov:0.0\ninvertYMouse:false\nrawMouseInput:true\nkey_key.forward:key.keyboard.w\nkey_key.jump:key.keyboard.space\nkey_key.sprint:key.keyboard.r\nkey_key.attack:key.mouse.left\nkey_key.drop:key.keyboard.world.1\n";

    #[test]
    fn reads_sensitivity_fov_and_bindings() {
        let options = parse_options(Some(OPTIONS));
        assert!(options.from_file);
        assert!((options.fov - 70.0).abs() < 1e-9);
        assert_eq!(options.bindings["forward"], Binding::Key(Key { scan: 0x11, extended: false }));
        assert_eq!(options.bindings["sprint"], Binding::Key(Key { scan: 0x13, extended: false }));
        assert_eq!(options.bindings["jump"], Binding::Key(Key { scan: 0x39, extended: false }));
        assert_eq!(options.bindings["attack"], Binding::Mouse(Button::Left));
        // Not in the file: Minecraft's default.
        assert_eq!(options.bindings["inventory"], Binding::Key(Key { scan: 0x12, extended: false }));
        assert_eq!(options.bindings["hotbar.1"], Binding::Key(Key { scan: 0x02, extended: false }));
        assert_eq!(options.bindings["hotbar.9"], Binding::Key(Key { scan: 0x0A, extended: false }));
        // A key NOVA can't press is named, not guessed.
        assert!(options.unknown.iter().any(|u| u.starts_with("drop")));
        let defaults = parse_options(None);
        assert!(!defaults.from_file && defaults.unknown.is_empty());
        assert!((parse_options(Some("fov:1.0")).fov - 110.0).abs() < 1e-9);
    }

    #[test]
    fn turns_by_exact_angles() {
        let options = parse_options(Some(OPTIONS));
        // At 100 % sensitivity a count is 0.15°: a quarter turn is 600 counts.
        assert!((options.degrees_per_count() - 0.15).abs() < 1e-12);
        assert_eq!(options.counts(90.0, 0.0), (600, 0));
        // Up means moving the mouse forward (negative y), unless inverted.
        assert_eq!(options.counts(0.0, 30.0), (0, -200));
        let inverted = parse_options(Some("invertYMouse:true"));
        assert_eq!(inverted.counts(0.0, 30.0), (0, 200));
        // Slower sensitivity: more counts for the same turn.
        let slow = parse_options(Some("mouseSensitivity:0.2"));
        assert!(slow.counts(90.0, 0.0).0 > 600);
    }

    #[test]
    fn aims_with_the_field_of_view() {
        let options = parse_options(Some(OPTIONS));
        // The top edge of the picture is half the vertical field of view up.
        let (right, up) = options.angles_to(0.0, -540.0, 1080.0);
        assert!(right.abs() < 1e-9 && (up - 35.0).abs() < 1e-6);
        let (right, _) = options.angles_to(540.0, 0.0, 1080.0);
        assert!((right - 35.0).abs() < 1e-6);
        let (center_r, center_u) = options.angles_to(0.0, 0.0, 1080.0);
        assert!(center_r.abs() < 1e-12 && center_u.abs() < 1e-12);
    }

    #[test]
    fn steps_are_checked_and_capped() {
        assert_eq!(parse_step(&serde_json::json!({ "action": "walk", "seconds": 60 })).unwrap(), Step::Walk { direction: "forward".into(), seconds: MAX_HOLD_SECONDS, sprint: false, jump: false });
        assert_eq!(parse_step(&serde_json::json!({ "action": "turn", "degrees": 720 })).unwrap(), Step::Turn { degrees: 360.0 });
        assert_eq!(parse_step(&serde_json::json!({ "action": "mine", "seconds": 2.5 })).unwrap(), Step::Attack { seconds: 2.5 });
        assert_eq!(parse_step(&serde_json::json!({ "action": "hotbar", "slot": 3 })).unwrap(), Step::Hotbar { slot: 3 });
        assert!(parse_step(&serde_json::json!({ "action": "hotbar", "slot": 10 })).is_err());
        assert!(parse_step(&serde_json::json!({ "action": "walk", "direction": "up" })).is_err());
        assert!(parse_step(&serde_json::json!({ "action": "fly" })).is_err());
        assert!(parse_step(&serde_json::json!({ "action": "aim", "x": 10 })).is_err());
    }

    #[test]
    fn every_key_name_maps_to_its_place() {
        assert_eq!(scan_code("a"), Some(Key { scan: 0x1E, extended: false }));
        assert_eq!(scan_code("m"), Some(Key { scan: 0x32, extended: false }));
        assert_eq!(scan_code("0"), Some(Key { scan: 0x0B, extended: false }));
        assert_eq!(scan_code("f12"), Some(Key { scan: 0x58, extended: false }));
        assert_eq!(scan_code("right.control"), Some(Key { scan: 0x1D, extended: true }));
        assert_eq!(scan_code("world.1"), None);
    }
}
