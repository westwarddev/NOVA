//! NOVA Live writes down what is said: one sentence ("Tippe Hallo Max"), or everything until
//! "Diktat beenden". Only into a field the keyboard is in, and never into a terminal, a password
//! or Windows' own consoles.

use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Runtime};

use super::command::{self, Command, Parsed};
use super::deeds::hands_off;
use super::dictate::{self, Dictated, Typed};
use super::{front_window, is_browser, show, update, Done, Hands};
use crate::agent::pc;

/// A dictation that runs, with what was written so far (to take it back).
#[derive(Default)]
pub struct Dictation {
    pieces: Vec<Piece>,
}

struct Piece {
    window: isize,
    characters: u32,
    /// It ended the line: the next one begins without a space.
    line: bool,
}

/// What the keyboard writes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cursor {
    Field,
    /// A button, a page, a game: letters there would be shortcuts.
    Nowhere,
    Secret,
    /// The app doesn't say.
    Unknown,
}

fn cursor(window: &pc::Target) -> Cursor {
    // Apps made of web pages only tell once someone has asked.
    for wait in [0, 200, 300] {
        std::thread::sleep(Duration::from_millis(wait));
        match pc::focused(Duration::from_millis(700)) {
            None => return Cursor::Unknown,
            Some(field) if field.secret || (is_browser(window) && pc::refused_on_page(&field.name, true).is_some()) => return Cursor::Secret,
            Some(field) if field.writes || writes_anywhere(window) => return Cursor::Field,
            Some(_) => {}
        }
    }
    Cursor::Nowhere
}

/// An editor that doesn't say so itself. Not its dialogs: "n" is "Nicht speichern" there.
fn writes_anywhere(window: &pc::Target) -> bool {
    pc::is_for_writing(&window.label) && !pc::is_dialog(window.hwnd)
}

const NO_SECRETS: &str = "Passwörter und Kartennummern tippe ich nicht. Das machst du selbst.";
const NO_FIELD: &str = "Klick zuerst in das Feld, in das ich schreiben soll.";

/// "Schreib …", "Tippe … und drück Enter".
pub fn once(typed: &Typed) -> Result<Done, String> {
    let Some(front) = front_window() else { return Ok(Done::Ai) };
    // A command for a terminal is the AI's: it looks at what it would run, and asks.
    if pc::runs_what_is_typed(&front) || (!typed.sure && hands_off(&front).is_some()) {
        return Ok(Done::Ai);
    }
    if let Some(no) = hands_off(&front) {
        return Ok(no);
    }
    match cursor(&front) {
        Cursor::Secret => return Ok(Done::No(NO_SECRETS.into())),
        Cursor::Field => {}
        Cursor::Unknown if typed.sure => {}
        // "Schreib Max, dass ich später komme" is no text for a field. And with nothing to write
        // into, the AI looks for the field that is meant.
        _ if typed.sure => return Err("Der Cursor steht in keinem Textfeld.".into()),
        _ => return Ok(Done::Ai),
    }
    if typed.enter && super::grave(&front) {
        return Ok(Done::Ai);
    }
    write(&front, &typed.text)?;
    if typed.enter {
        pc::send_input(&front, &[pc::parse_combo("enter")?], 1, None)?;
    }
    Ok(Done::Did(format!("„{}“ geschrieben", shortened(&typed.text))))
}

fn shortened(text: &str) -> String {
    let short: String = text.chars().take(28).collect();
    if short.len() < text.len() { format!("{} …", short.trim_end()) } else { short }
}

fn write(window: &pc::Target, text: &str) -> Result<(), String> {
    let text: String = text.chars().take(pc::MAX_TEXT).collect();
    pc::send_input(window, &[], 1, Some(&text)).map(|_| ())
}

pub fn begin<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands) -> Done {
    if let Some(front) = front_window() {
        if pc::runs_what_is_typed(&front) {
            return Done::No("In ein Terminal diktiere ich nichts: Dort wäre jeder Satz ein Befehl.".into());
        }
        if let Some(no) = hands_off(&front) {
            return no;
        }
        if cursor(&front) == Cursor::Secret {
            return Done::No(NO_SECRETS.into());
        }
    }
    memory.writing = Some(Dictation::default());
    // A thought takes longer than a command: only a longer quiet ends the phrase.
    crate::speech::stt::live::PATIENT.store(true, Ordering::SeqCst);
    update(app, |state| state.dictating = true);
    Done::Did("Ich schreibe mit. „Diktat beenden“ hört auf.".into())
}

pub fn end<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands) {
    memory.writing = None;
    crate::speech::stt::live::PATIENT.store(false, Ordering::SeqCst);
    update(app, |state| state.dictating = false);
}

/// A phrase said during the dictation. True: it was for something else ("Live beenden").
pub fn heard<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) -> bool {
    let ends_live = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "live" | "mikrofon" | "mikro"));
    if ends_live && command::parse(text) == Parsed::Fast(Command::Stop) {
        end(app, memory);
        return true;
    }
    let what = dictate::dictated(text);
    if what == Dictated::End {
        end(app, memory);
        show(app, Some("Diktat beendet".into()), None);
        return false;
    }
    match note(memory, what) {
        Ok(did) => show(app, did, None),
        Err(problem) => show(app, None, Some(problem)),
    }
    false
}

/// Writes it, or does what it says. The text: what to tell the user about it, if anything.
fn note(memory: &mut Hands, what: Dictated) -> Result<Option<String>, String> {
    let Some(dictation) = memory.writing.as_mut() else { return Ok(None) };
    // Wherever the cursor is now: a dictation can go on in another window.
    let window = front_window().ok_or(NO_FIELD)?;
    if pc::runs_what_is_typed(&window) {
        return Err("In ein Terminal diktiere ich nichts: Dort wäre jeder Satz ein Befehl.".into());
    }
    if let Some(Done::No(why)) = hands_off(&window) {
        return Err(why);
    }
    match cursor(&window) {
        Cursor::Secret => return Err(NO_SECRETS.into()),
        Cursor::Nowhere => return Err(NO_FIELD.into()),
        Cursor::Field | Cursor::Unknown => {}
    }
    let keys = |keys: &str, times: u32| -> Result<(), String> { pc::send_input(&window, &[pc::parse_combo(keys)?], times, None).map(|_| ()) };
    // Shift+Enter: in a chat Enter alone would send it.
    let line = if writes_anywhere(&window) { "enter" } else { "shift+enter" };
    if pc::is_dialog(window.hwnd) && matches!(what, Dictated::NewLine | Dictated::NewParagraph) {
        // Enter in any form is its button there.
        return Err("Hier gibt es keine neue Zeile.".into());
    }
    let before = dictation.pieces.last().filter(|piece| piece.window == window.hwnd).map(|piece| (piece.characters, piece.line));
    let mut wrote = |characters: u32, line: bool| dictation.pieces.push(Piece { window: window.hwnd, characters, line });
    match what {
        Dictated::Text(text) if text.is_empty() => {}
        Dictated::Text(text) => {
            let text = format!("{}{text}", if before.is_some_and(|(_, line)| !line) { dictate::joins(&text) } else { "" });
            write(&window, &text)?;
            wrote(text.chars().count() as u32, false);
        }
        Dictated::NewLine => {
            keys(line, 1)?;
            wrote(1, true);
        }
        Dictated::NewParagraph => {
            keys(line, 2)?;
            wrote(2, true);
        }
        Dictated::TakeBack => {
            let Some((characters, _)) = before else { return Ok(Some("Hier habe ich noch nichts geschrieben.".into())) };
            pc::erase(&window, characters)?;
            dictation.pieces.pop();
            return Ok(Some("Gelöscht".into()));
        }
        Dictated::Enter => {
            keys("enter", 1)?;
            wrote(0, true);
            // After Enter in a chat the field is empty: there is nothing left to take back.
            if line != "enter" {
                dictation.pieces.clear();
            }
            return Ok(Some("Enter".into()));
        }
        Dictated::Send => return Ok(Some("Zum Abschicken sag „Enter“.".into())),
        Dictated::End => {}
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_sentences_are_shown_short() {
        assert_eq!(shortened("Hallo Max"), "Hallo Max");
        assert_eq!(shortened("Ich komme heute erst um acht nach Hause"), "Ich komme heute erst um acht …");
    }
}
