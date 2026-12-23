//! The log for finding faults ("Protokoll für die Fehlersuche"): what NOVA Live understood, what
//! NOVA then did step by step, and what went wrong, in `nova-protokoll.txt` in NOVA's local data
//! folder. Off until the user switches it on. It stays on this PC; NOVA sends it nowhere.
//!
//! SECURITY: what is typed or dictated for the user is never written down, only how long it was:
//! it may be a password or a letter.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, State};

use crate::storage::{self, Database};

type CommandResult<T> = Result<T, String>;

const KEY: &str = "nova.faultlog";
const FILE: &str = "nova-protokoll.txt";
/// Past this the older half goes.
const MOST: u64 = 1_500_000;
/// One line never gets longer.
const LINE: usize = 1200;
/// What a tool is given under these names is for a field or a letter, not for the log.
const PRIVATE: &[&str] = &["text", "content", "body", "message", "value", "script", "command", "password", "subject", "to", "cc", "bcc", "account", "note", "notes", "title", "caption", "fact", "memory", "say", "prompt"];
/// Under these it is what something is called. A button's name is short and needed to find a fault;
/// a longer one is a headline, a mail's line or the title of a letter.
const NAMES: &[&str] = &["element", "to_element", "window", "target", "name", "new_name", "label", "step", "query", "task"];
const LONGEST_NAME: usize = 40;

static ON: AtomicBool = AtomicBool::new(false);
static PLACE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Writes one line, if the log is on. `what` is a word for the part of NOVA that writes.
pub fn note(what: &str, text: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    let mut line: String = text().chars().map(|c| if c.is_control() { ' ' } else { c }).take(LINE + 1).collect();
    if line.chars().count() > LINE {
        line.pop();
        line.push('…');
    }
    let place = PLACE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = place.as_ref() else { return };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MOST) {
        shorten(path);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{}  {what:<8} {line}", now());
    }
}

/// How a step went and how long it took.
pub fn went<T>(took: Duration, result: &Result<T, String>, said: impl FnOnce(&T) -> String) -> String {
    match result {
        Ok(done) => format!("ok nach {} ms: {}", took.as_millis(), said(done)),
        Err(why) => format!("FEHLER nach {} ms: {why}", took.as_millis()),
    }
}

/// What a tool was given, without what is private in it.
pub fn input(value: &Value) -> String {
    fn clean(value: &Value) -> Value {
        match value {
            Value::Object(map) => map
                .iter()
                .map(|(key, inner)| {
                    let long = NAMES.contains(&key.as_str()) && inner.as_str().is_some_and(|name| name.chars().count() > LONGEST_NAME);
                    let hidden = long || (PRIVATE.contains(&key.as_str()) && !inner.is_null());
                    let shown = match inner {
                        Value::String(text) if hidden => Value::String(format!("({} Zeichen)", text.chars().count())),
                        _ if hidden => Value::String("(nicht gezeigt)".into()),
                        inner => clean(inner),
                    };
                    (key.clone(), shown)
                })
                .collect(),
            Value::Array(list) => list.iter().map(clean).collect(),
            // Now and then a whole list comes as text, with everything in it.
            Value::String(text) if text.trim_start().starts_with(['[', '{']) => serde_json::from_str(text).map_or_else(|_| Value::String(format!("({} Zeichen)", text.chars().count())), |inner| clean(&inner)),
            Value::String(text) => Value::String(without_addresses(text)),
            other => other.clone(),
        }
    }
    clean(value).to_string()
}

/// What NOVA says about something on the screen, without what that is called: a button's name can be
/// a line of a mail, and a window's title the name of a letter. What stands in „“ is only counted,
/// and so is all that stands in front of a window's program, as in "Kontoauszug - Edge (msedge)".
pub fn nameless(text: &str) -> String {
    let mut counted = String::new();
    let (mut depth, mut inside) = (0, 0);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        // A name can have quotes in it: „Er sagte “Hallo” zu ihr“.
        let opens = c == '„' || (c == '“' && letters.peek().is_some_and(|next| next.is_alphanumeric()));
        let closes = !opens && depth > 0 && matches!(c, '“' | '”');
        depth = if opens { depth + 1 } else if closes { depth - 1 } else { depth };
        match depth {
            0 if closes => counted.push_str(&format!("{} Zeichen{c}", std::mem::take(&mut inside))),
            0 => counted.push(c),
            1 if opens => counted.push(c),
            _ => inside += 1,
        }
    }
    if depth > 0 {
        counted.push_str(&format!("{inside} Zeichen"));
    }
    let mut shown = String::new();
    let mut rest = counted.as_str();
    while let Some((from, to)) = program_in(rest) {
        let title = rest[..from].rfind('“').map_or(0, |at| at + '“'.len_utf8());
        shown.push_str(&rest[..title]);
        let title = &rest[title..from];
        if !title.trim().is_empty() {
            shown.push_str(&format!("{}({} Zeichen)", if title.starts_with(' ') { " " } else { "" }, title.trim().chars().count()));
        }
        shown.push_str(&rest[from..to]);
        rest = &rest[to..];
    }
    shown.push_str(rest);
    without_addresses(&shown)
}

/// Where the next program stands as a window's label has it, " (msedge)".
fn program_in(text: &str) -> Option<(usize, usize)> {
    text.match_indices(" (").find_map(|(from, _)| {
        let name = &text[from + 2..];
        let name = &name[..name.find(')')?];
        let fits = !name.is_empty() && name.chars().all(|c| c.is_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | '+' | ' ')) && name.contains(char::is_alphabetic);
        fits.then_some((from, from + 2 + name.len() + 1))
    })
}

/// Behind the "?" of an address stands what was searched for or is to be sent, and a mail address is
/// somebody's.
fn without_addresses(text: &str) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|word| {
            let end = &word[word.trim_end().len()..];
            match word {
                word if word.contains("://") => word.find(['?', '#']).map_or(word.to_string(), |at| format!("{}…{end}", &word[..at])),
                word if word.contains('@') => format!("(Adresse){end}"),
                word => word.to_string(),
            }
        })
        .collect()
}

/// Tools whose answers are about NOVA's own steps on the screen. Everything else may bring back a
/// mail, a page or a file.
const OWN_STEPS: &[&str] = &["draw", "mouse", "use_element", "send_input", "window_action", "open_app", "open_website", "search_web_in_browser", "spotify_play", "spotify_control", "media_control", "start_game", "show_on_screen"];
/// Even what goes wrong with them may repeat what is in them.
const NOT_EVEN_ERRORS: &[&str] = &["powershell", "write_mail", "discord_send", "clipboard", "memory", "create_document"];

/// What a tool answered, as far as it is nobody's business but NOVA's.
pub fn answer(name: &str, content: &str, is_error: bool) -> String {
    if OWN_STEPS.contains(&name) || (is_error && !NOT_EVEN_ERRORS.contains(&name)) {
        // What couldn't be read as JSON goes back to the AI whole, with all it wanted to type.
        if !content.starts_with("{\"INVALID_JSON\"") {
            return nameless(content).chars().take(600).collect();
        }
    }
    format!("({} Zeichen)", content.chars().count())
}

fn shorten(path: &std::path::Path) {
    let Ok(text) = std::fs::read(path) else { return };
    let half = text.len() / 2;
    let from = text[half..].iter().position(|b| *b == b'\n').map_or(half, |at| half + at + 1);
    let _ = std::fs::write(path, &text[from..]);
}

#[cfg(windows)]
fn now() -> String {
    // SAFETY: only reads the clock.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}.{:02}. {:02}:{:02}:{:02}.{:03}", t.wDay, t.wMonth, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
}

#[cfg(not(windows))]
fn now() -> String {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or_else(|_| String::new(), |d| d.as_millis().to_string())
}

/// At NOVA's start: as the user left it.
pub fn start<R: Runtime>(app: &AppHandle<R>, db: &Database) {
    let Ok(dir) = app.path().app_local_data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    *PLACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.join(FILE));
    if db.with(|conn| storage::kv_get(conn, KEY)).ok().flatten().as_deref() == Some("on") {
        ON.store(true, Ordering::Relaxed);
        begun(app);
    }
}

/// A fault in NOVA's own code ends her on the spot: the log says where it was, and no key or mouse
/// button stays pressed that she held. What the fault says isn't kept, it may quote what was being
/// written.
pub fn watch_for_crashes() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |fault| {
        crate::control::input::release_in_a_crash();
        note("NOVA", || crashed(fault.location()));
        usual(fault);
    }));
}

fn crashed(place: Option<&std::panic::Location<'_>>) -> String {
    let thread = std::thread::current();
    format!("ABSTURZ in {}, Thread {}", place.map_or_else(|| "?".into(), |at| format!("{}:{}", at.file(), at.line())), thread.name().unwrap_or("ohne Namen"))
}

fn begun<R: Runtime>(app: &AppHandle<R>) {
    note("NOVA", || format!("Version {}, Protokoll läuft", app.package_info().version));
}

#[tauri::command]
pub async fn fault_log_status() -> CommandResult<bool> {
    Ok(on())
}

/// Switches the log on or off. Switched off, what was written goes too: the user is done with it.
#[tauri::command]
pub async fn fault_log_set<R: Runtime>(app: AppHandle<R>, db: State<'_, Database>, on: bool) -> CommandResult<bool> {
    db.with(|conn| storage::kv_set(conn, KEY, if on { "on" } else { "off" })).map_err(|e| e.to_string())?;
    let was = ON.swap(on, Ordering::Relaxed);
    if on && !was {
        begun(&app);
    } else if !on {
        if let Some(path) = PLACE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(on)
}

/// Shows the file in the Explorer.
#[tauri::command]
pub async fn fault_log_show() -> CommandResult<()> {
    let path = PLACE.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|path| path.exists()).ok_or("Es steht noch nichts im Protokoll.")?;
    crate::shell::reveal_path(&path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_typed_is_counted_and_not_kept() {
        let shown = input(&json!({ "action": "type", "text": "mein Passwort", "steps": [{ "value": "geheim" }, { "name": "OK" }], "to": ["a@b.de"], "message": null }));
        assert!(!shown.contains("Passwort") && !shown.contains("geheim") && !shown.contains("a@b"), "{shown}");
        assert!(shown.contains("(13 Zeichen)") && shown.contains("(6 Zeichen)") && shown.contains("\"OK\""), "{shown}");
        let shown = input(&json!({ "steps": "[{\"name\": \"OK\"}, {\"text\": \"geheim\"}]", "shapes": "[{\"text\": \"geheim" }));
        assert!(shown.contains("OK") && !shown.contains("geheim"), "{shown}");
    }

    #[test]
    fn what_a_tool_brought_back_from_elsewhere_is_only_counted() {
        assert_eq!(answer("mouse", "Clicked at 10, 20.", false), "Clicked at 10, 20.");
        assert_eq!(answer("read_file", "Liebe Oma", false), "(9 Zeichen)");
        assert_eq!(answer("read_file", "Die Datei gibt es nicht", true), "Die Datei gibt es nicht");
        assert_eq!(answer("write_mail", "an oma@example.com", true), "(18 Zeichen)");
        let raw = json!({ "INVALID_JSON": "{\"text\": \"geheim\"" }).to_string();
        assert!(!answer("send_input", &raw, true).contains("geheim"));
    }

    #[test]
    fn what_things_on_the_screen_are_called_is_only_counted() {
        for (said, kept) in [
            ("„Ihr Befund ist da“ angeklickt", "„17 Zeichen“ angeklickt"),
            ("„Er sagte „Hallo“ zu ihr“ (button) in Post - Edge (msedge)", "„23 Zeichen“ (button) (14 Zeichen) (msedge)"),
            ("Kündigung.docx - Word (winword) minimiert", "(21 Zeichen) (winword) minimiert"),
            ("In Kontoauszug - Edge (msedge) klickt NOVA nicht", "(21 Zeichen) (msedge) klickt NOVA nicht"),
            ("„abgeschnitten", "„13 Zeichen"),
            ("Opened https://wa.me/49123?text=Hallo%20Oma in the browser", "Opened https://wa.me/49123… in the browser"),
            ("550 <oma@example.com> unknown", "550 (Adresse) unknown"),
            ("Lauter: 40 %", "Lauter: 40 %"),
            ("Diese Stelle ist gerade auf keinem Bildschirm (weggescrollt, oder das Fenster ist minimiert).", "Diese Stelle ist gerade auf keinem Bildschirm (weggescrollt, oder das Fenster ist minimiert)."),
        ] {
            assert_eq!(nameless(said), kept, "{said}");
        }
        assert_eq!(answer("youtube", "Title: Mein Tag. Description: …", false), "(31 Zeichen)", "what a page says about a video");
        let shown = input(&json!({ "element": "Weiter", "window": "Kündigung meines Vertrags bei der Bank - Word (winword)", "title": "Liebe Oma", "url": "https://a.example/b?q=geheim", "x": 12, "path": "10,20 30,40" }));
        assert!(shown.contains("Weiter") && shown.contains("https://a.example/b…") && shown.contains("10,20 30,40") && shown.contains("12"), "{shown}");
        assert!(!shown.contains("Bank") && !shown.contains("Oma") && !shown.contains("geheim"), "{shown}");
    }

    #[test]
    fn it_writes_only_while_it_is_on_and_never_grows_without_end() {
        let path = std::env::temp_dir().join(format!("nova-faultlog-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        *PLACE.lock().unwrap() = Some(path.clone());
        note("Live", || panic!("nothing is put together while it is off"));
        assert!(!path.exists());
        ON.store(true, Ordering::Relaxed);
        note("Live", || format!("gehört\n{}", "x".repeat(5000)));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 1, "a line stays one line");
        assert!(text.contains("gehört x") && text.trim_end().ends_with('…') && text.chars().count() < LINE + 60);
        std::fs::write(&path, "alt\n".repeat(MOST as usize / 4 + 10)).unwrap();
        note("Live", || "neu".into());
        ON.store(false, Ordering::Relaxed);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.len() < MOST as usize && text.starts_with("alt\n") && text.trim_end().ends_with("neu"));
        *PLACE.lock().unwrap() = None;
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_crash_says_where_it_was() {
        let said = std::thread::Builder::new().name("nova-live-hands".into()).spawn(|| crashed(Some(std::panic::Location::caller()))).unwrap().join().unwrap();
        assert!(said.contains(".rs:") && said.contains("nova-live-hands"), "{said}");
        assert!(crashed(None).starts_with("ABSTURZ in ?"));
    }

    #[test]
    fn a_step_says_how_it_went() {
        assert_eq!(went(Duration::from_millis(12), &Ok("Haus"), |s| s.to_string()), "ok nach 12 ms: Haus");
        assert_eq!(went(Duration::from_millis(3), &Err::<(), _>("weg".into()), |()| String::new()), "FEHLER nach 3 ms: weg");
    }
}
