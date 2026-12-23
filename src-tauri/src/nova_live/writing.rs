//! NOVA Live writes down what is said: one sentence ("Tippe Hallo Max"), or everything until
//! "Diktat beenden". Only into a field the keyboard is in, and never into a terminal, a password
//! or Windows' own consoles.

use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

use super::command::{self, Command, Parsed};
use super::deeds::hands_off;
use super::dictate::{self, Dictated, Typed};
use super::{front_window, is_browser, lock, show, update, Done, Hands, Phase};
use crate::agent::guard::names_a_program;
use crate::agent::pc;

/// A dictation that runs, with what was written so far (to take it back).
#[derive(Default)]
pub struct Dictation {
    pieces: Vec<Piece>,
}

/// Something written, as it stands there; a new line is "\n".
struct Piece {
    window: isize,
    /// What the app calls the field.
    field: String,
    text: String,
    /// The app says there is nothing in front of the cursor, right after this was written: Google
    /// Docs and code editors take the keys in a field of their own that is always empty.
    unseen: bool,
}

/// What the keyboard writes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cursor {
    Field,
    /// A button, a page, a game: letters there would be shortcuts.
    Nowhere,
    Secret,
    /// The command line inside a program: what is written there runs.
    CommandLine,
    /// The app doesn't say.
    Unknown,
}

/// That, and what the app calls the field.
fn cursor(window: &pc::Target) -> (Cursor, String) {
    if pc::runs_what_is_typed(window) || is_command_line(&window.label, "") {
        return (Cursor::CommandLine, String::new());
    }
    // Apps made of web pages only tell once someone has asked.
    for wait in [0, 200, 300] {
        std::thread::sleep(Duration::from_millis(wait));
        match pc::focused(Duration::from_millis(700)) {
            None => return (Cursor::Unknown, String::new()),
            Some(field) if field.secret || (is_browser(window) && pc::refused_on_page(&field.name, true).is_some()) => return (Cursor::Secret, field.name),
            Some(field) if is_command_line(&window.label, &field.name) => return (Cursor::CommandLine, field.name),
            Some(field) if field.writes || writes_anywhere(window) => return (Cursor::Field, field.name),
            Some(_) => {}
        }
    }
    (Cursor::Nowhere, String::new())
}

/// Terminals that go by another name, and the one an editor has at the bottom ("Terminal 1, bash").
/// A file called "terminal.rs" isn't one.
fn is_command_line(label: &str, field: &str) -> bool {
    const TERMINALS: &[&str] = &["putty", "tabby", "warp", "wezterm-gui", "alacritty", "hyper", "termius", "mobaxterm"];
    TERMINALS.iter().any(|name| label.ends_with(&format!("({name})"))) || (pc::may_hold_a_command_line(label) && field.split([' ', ',']).next().is_some_and(|word| word.eq_ignore_ascii_case("terminal")))
}

/// Where Enter could start something: Explorer's address bar and the Start menu, or a program with
/// a terminal in it that doesn't tell where the keyboard is.
fn enter_may_start(cursor: Cursor, label: &str) -> bool {
    pc::opens_files(label) || cursor == Cursor::Unknown && pc::may_hold_a_command_line(label)
}

/// An editor that doesn't say so itself. Not its dialogs: "n" is "Nicht speichern" there.
fn writes_anywhere(window: &pc::Target) -> bool {
    pc::is_for_writing(&window.label) && !pc::is_dialog(window.hwnd)
}

const NO_SECRETS: &str = "Passwörter und Kartennummern tippe ich nicht. Das machst du selbst.";
const NO_FIELD: &str = "Klick zuerst in das Feld, in das ich schreiben soll.";
const NO_ENTER: &str = "Enter könnte hier etwas starten. Drück es bitte selbst.";
const NO_TERMINAL: &str = "In ein Terminal diktiere ich nichts: Dort wäre jeder Satz ein Befehl.";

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
    // "Tippe cmd" in the Start menu or Explorer's address bar is the beginning of a terminal, and a
    // file called "start.bat" runs once it is saved.
    if pc::opens_files(&front.label) && command::careful(&typed.text) || typed.enter && names_a_program(&typed.text) {
        return Ok(Done::Ai);
    }
    let (cursor, field) = cursor(&front);
    match cursor {
        Cursor::Secret => return Ok(Done::No(NO_SECRETS.into())),
        Cursor::CommandLine => return Ok(Done::Ai),
        _ if (typed.enter || typed.text.contains('\n')) && enter_may_start(cursor, &front.label) => return Ok(Done::Ai),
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
    // Whatever stops it stopped it for good, and a part may stand there already: the AI would
    // write all of it once more.
    match write_behind(&front, &field, &typed.text, typed.enter) {
        Ok(()) => Ok(Done::Did(format!("„{}“ geschrieben", shortened(&typed.text)))),
        Err(problem) => Ok(Done::No(problem)),
    }
}

/// What NOVA wrote last, a single sentence or the end of a dictation: "Schreib Hallo", "Schreib wie
/// geht's" are two words apart.
static WROTE: Mutex<Option<(Piece, Instant)>> = Mutex::new(None);

/// "Drück Enter" as a sentence of its own, right after NOVA wrote where Enter could start that.
pub fn enter_runs_it(window: &pc::Target) -> bool {
    let wrote = lock(&WROTE).as_ref().filter(|(piece, at)| piece.window == window.hwnd && at.elapsed() < Duration::from_secs(60)).map(|(piece, _)| names_a_program(&piece.text));
    // "Tippe start.bat", "Drück Enter" in "Speichern unter": that makes a program of the file.
    wrote == Some(true) || wrote.is_some() && pc::may_hold_a_command_line(&window.label) && enter_may_start(cursor(window).0, &window.label)
}

fn write_behind(window: &pc::Target, field: &str, text: &str, enter: bool) -> Result<(), String> {
    let last = lock(&WROTE).take().filter(|(piece, at)| piece.window == window.hwnd && at.elapsed() < Duration::from_secs(60)).map(|(piece, _)| piece);
    let before = in_front_of_it(pc::before_cursor(BEFORE, PATIENCE), last.as_ref(), field);
    let text = if dictate::joins(&before, text) { format!(" {text}") } else { text.to_string() };
    write(window, &text)?;
    if enter {
        pc::send_input(window, &[pc::parse_combo("enter")?], 1, None)?;
    } else {
        *lock(&WROTE) = Some((Piece { window: window.hwnd, field: field.into(), text, unseen: is_unseen() }, Instant::now()));
    }
    Ok(())
}

fn shortened(text: &str) -> String {
    let short: String = text.chars().take(28).collect::<String>().replace('\n', " ");
    if short.len() < text.len() { format!("{} …", short.trim_end()) } else { short }
}

/// So much of what stands in front of the cursor is looked at, and so long the app may take.
const BEFORE: usize = 24;
const PATIENCE: Duration = Duration::from_millis(700);

/// What stands in front of the cursor: as the app tells it (`seen`), or else what NOVA wrote there
/// last (`ours`).
fn in_front_of_it(seen: Option<String>, ours: Option<&Piece>, field: &str) -> String {
    let elsewhere = |ours: &Piece| !field.is_empty() && !ours.field.is_empty() && ours.field != field;
    match (seen, ours) {
        // The next cell of a table, another field.
        (None, Some(ours)) if elsewhere(ours) => String::new(),
        // Right after a new line some apps still tell of the line before it.
        (_, Some(ours)) if ours.text.ends_with('\n') => ours.text.clone(),
        // Otherwise the field really is empty: another one, or a message the user sent meanwhile.
        (Some(seen), Some(ours)) if seen.is_empty() && ours.unseen && !elsewhere(ours) => ours.text.clone(),
        (Some(seen), _) => seen,
        (None, ours) => ours.map(|ours| ours.text.clone()).unwrap_or_default(),
    }
}

/// Whether what NOVA wrote last still stands in front of the cursor. If the app doesn't tell, or
/// there is nothing at all, it can't do any harm to go by it. Only letters and digits count:
/// programs change quotes, dashes and spaces.
fn still_there(seen: Option<&str>, ours: &str) -> bool {
    let core = |text: &str| -> Vec<char> { text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() };
    let (seen, ours) = (core(seen.unwrap_or_default()), core(ours));
    let same = seen.iter().rev().zip(ours.iter().rev()).take_while(|(a, b)| a == b).count();
    seen.is_empty() || ours.is_empty() || same == seen.len().min(ours.len()) || same >= 6
}

fn is_unseen() -> bool {
    pc::before_cursor(BEFORE, PATIENCE).is_some_and(|seen| seen.is_empty())
}

/// Shift+Enter: in a chat Enter alone would send it.
fn line_key(window: &pc::Target) -> &'static str {
    if writes_anywhere(window) { "enter" } else { "shift+enter" }
}

fn write(window: &pc::Target, text: &str) -> Result<(), String> {
    let text: String = text.chars().take(pc::MAX_TEXT).collect();
    if text.contains('\n') && pc::is_dialog(window.hwnd) {
        // Enter in any form is its button there.
        return Err("Hier gibt es keine neue Zeile.".into());
    }
    for (at, line) in text.split('\n').enumerate() {
        if at > 0 {
            pc::send_input(window, &[pc::parse_combo(line_key(window))?], 1, None)?;
        }
        if !line.is_empty() {
            pc::send_input(window, &[], 1, Some(line))?;
        }
    }
    Ok(())
}

pub fn begin<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands) -> Done {
    let mut did = "Ich schreibe mit. „Diktat beenden“ hört auf.";
    if let Some(front) = front_window() {
        if pc::runs_what_is_typed(&front) {
            return Done::No(NO_TERMINAL.into());
        }
        if let Some(no) = hands_off(&front) {
            return no;
        }
        match cursor(&front).0 {
            Cursor::Secret => return Done::No(NO_SECRETS.into()),
            Cursor::CommandLine => return Done::No(NO_TERMINAL.into()),
            Cursor::Nowhere => did = "Ich schreibe mit, sobald du in ein Textfeld klickst.",
            Cursor::Field | Cursor::Unknown => {}
        }
    } else {
        did = "Ich schreibe mit, sobald du in ein Textfeld klickst.";
    }
    memory.writing = Some(Dictation::default());
    // A thought takes longer than a command: only a longer quiet ends the phrase.
    crate::speech::stt::live::PATIENT.store(true, Ordering::SeqCst);
    update(app, |state| state.dictating = true);
    Done::Did(did.into())
}

pub fn end<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands) {
    if let Some(piece) = memory.writing.take().and_then(|mut dictation| dictation.pieces.pop()) {
        *lock(&WROTE) = Some((piece, Instant::now()));
    }
    crate::speech::stt::live::PATIENT.store(false, Ordering::SeqCst);
    update(app, |state| state.dictating = false);
}

/// A phrase said during the dictation. True: it was for something else ("Live beenden"), or there is
/// more to do with it ("Diktat beenden und speichern").
pub fn heard<R: Runtime>(app: &AppHandle<R>, memory: &mut Hands, text: &str) -> bool {
    let ends_live = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "live" | "mikrofon" | "mikro"));
    if ends_live && command::parse(text) == Parsed::Fast(Command::Stop) || dictate::ends_for_more(text) {
        end(app, memory);
        return true;
    }
    let mut parts = dictate::dictated(text);
    // A cough: what stands there about the last phrase goes on standing there.
    if parts.is_empty() {
        update(app, |state| state.phase = Phase::Listening);
        return false;
    }
    let over = parts.contains(&Dictated::End);
    parts.retain(|part| *part != Dictated::End);
    let written = if parts.is_empty() { Ok(None) } else { note(memory, parts) };
    if over {
        end(app, memory);
        show(app, Some("Diktat beendet".into()), written.err());
        return false;
    }
    match written {
        Ok(did) => show(app, did, None),
        Err(problem) => show(app, None, Some(problem)),
    }
    false
}

/// Writes it, or does what it says. The text: what to tell the user about it, if anything.
fn note(memory: &mut Hands, parts: Vec<Dictated>) -> Result<Option<String>, String> {
    let Some(dictation) = memory.writing.as_mut() else { return Ok(None) };
    if parts == [Dictated::Send] {
        return Ok(Some("Zum Abschicken sag „Enter“.".into()));
    }
    // Wherever the cursor is now: a dictation can go on in another window.
    let window = front_window().ok_or(NO_FIELD)?;
    if let Some(Done::No(why)) = hands_off(&window) {
        return Err(why);
    }
    let (cursor, field) = cursor(&window);
    match cursor {
        Cursor::Secret => return Err(NO_SECRETS.into()),
        Cursor::Nowhere => return Err(NO_FIELD.into()),
        Cursor::CommandLine => return Err(NO_TERMINAL.into()),
        Cursor::Field | Cursor::Unknown => {}
    }
    let no_enter = enter_may_start(cursor, &window.label);
    let mut did = None;
    for (at, part) in parts.into_iter().enumerate() {
        if no_enter && matches!(part, Dictated::NewLine | Dictated::NewParagraph | Dictated::Enter) {
            return Err(NO_ENTER.into());
        }
        // The same as in `once`: a file called "start.bat", and a dialog that asks whether to delete.
        if part == Dictated::Enter && (dictation.names_a_program(window.hwnd) || super::grave(&window)) {
            return Err(NO_ENTER.into());
        }
        // Between two parts of one phrase nobody but NOVA writes, and the app may not have told of
        // it yet.
        let seen = || if at == 0 { pc::before_cursor(BEFORE, PATIENCE) } else { None };
        did = dictation.add(&window, &field, part, &seen)?;
    }
    Ok(did)
}

impl Dictation {
    /// Whether the line written last in that window is the name of a program.
    fn names_a_program(&self, window: isize) -> bool {
        let line: String = self.pieces.iter().filter(|piece| piece.window == window).map(|piece| piece.text.as_str()).collect();
        line.rsplit('\n').next().is_some_and(names_a_program)
    }

    /// The last piece in that window.
    fn last(&self, window: isize) -> Option<usize> {
        self.pieces.iter().rposition(|piece| piece.window == window)
    }

    /// Whether nobody wrote on behind that piece. A new line has no letters to go by: there it is
    /// what stands before it.
    fn untouched(&self, at: usize, field: &str, seen: Option<&str>) -> bool {
        let piece = &self.pieces[at];
        // An app that only tells the name of the field: another one than that.
        if seen.is_none() && !field.is_empty() && !piece.field.is_empty() && piece.field != field {
            return false;
        }
        let ours = self.pieces[..=at].iter().rev().filter(|p| p.window == piece.window).find(|p| p.text.contains(char::is_alphanumeric));
        still_there(seen, ours.map_or("", |ours| &ours.text))
    }

    fn add(&mut self, window: &pc::Target, field: &str, part: Dictated, seen: &dyn Fn() -> Option<String>) -> Result<Option<String>, String> {
        const CHANGED: &str = "Vor dem Cursor steht inzwischen etwas anderes. Das lasse ich stehen.";
        let last = self.last(window.hwnd);
        let piece = |text: String| Piece { window: window.hwnd, field: field.into(), unseen: !text.ends_with('\n') && is_unseen(), text };
        match part {
            Dictated::Text(text) => {
                let before = in_front_of_it(seen(), last.map(|at| &self.pieces[at]), field);
                let (less, text) = dictate::continued(&before, &text);
                if less > 0 {
                    pc::erase(window, less)?;
                }
                write(window, &text)?;
                let gone = &before[before.char_indices().rev().take(less as usize).last().map_or(before.len(), |(at, _)| at)..];
                let mark = !text.contains(char::is_alphanumeric);
                match last.map(|at| &mut self.pieces[at]).filter(|piece| less > 0 && piece.text.ends_with(gone)) {
                    // A mark instead of another: still the same piece.
                    Some(piece) if mark => piece.text.replace_range(piece.text.len() - gone.len().., &text),
                    other => {
                        if let Some(before) = other {
                            before.text.truncate(before.text.len() - gone.len());
                        }
                        self.pieces.push(piece(text));
                    }
                }
            }
            Dictated::NewLine | Dictated::NewParagraph => {
                let lines = if part == Dictated::NewLine { "\n" } else { "\n\n" };
                write(window, lines)?;
                self.pieces.push(piece(lines.into()));
                self.only_this_cell(window);
            }
            Dictated::TakeBack | Dictated::TakeBackWord | Dictated::TakeBackAll => {
                let Some(mut at) = last else { return Ok(Some("Hier habe ich noch nichts geschrieben.".into())) };
                if !self.untouched(at, field, seen().as_deref()) {
                    return Err(CHANGED.into());
                }
                loop {
                    let piece = &mut self.pieces[at];
                    let from = if part == Dictated::TakeBackWord { last_word(&piece.text) } else { 0 };
                    pc::erase(window, piece.text[from..].chars().count() as u32)?;
                    piece.text.truncate(from);
                    if from == 0 {
                        self.pieces.remove(at);
                    }
                    if part != Dictated::TakeBackAll {
                        return Ok(Some("Gelöscht".into()));
                    }
                    let Some(before) = self.last(window.hwnd) else { return Ok(Some("Alles gelöscht".into())) };
                    at = before;
                    // What the user typed in between stays, and what is in front of it. The app
                    // takes a moment to tell what stands there now.
                    let there = [150, 350].iter().any(|wait| {
                        std::thread::sleep(Duration::from_millis(*wait));
                        self.untouched(at, field, seen().as_deref())
                    });
                    if !there {
                        return Err(CHANGED.into());
                    }
                }
            }
            Dictated::Enter => {
                pc::send_input(window, &[pc::parse_combo("enter")?], 1, None)?;
                if line_key(window) == "enter" {
                    self.pieces.push(piece("\n".into()));
                    self.only_this_cell(window);
                } else {
                    // After Enter in a chat the field is empty: there is nothing left to take back.
                    self.pieces.retain(|piece| piece.window != window.hwnd);
                }
                return Ok(Some("Enter".into()));
            }
            Dictated::Send => return Ok(Some("Zum Abschicken sag „Enter“.".into())),
            Dictated::End => {}
        }
        Ok(None)
    }

    /// In a table Enter goes on to the next cell, and taking back would empty that one.
    fn only_this_cell(&mut self, window: &pc::Target) {
        if window.label.ends_with("(excel)") {
            self.pieces.retain(|piece| piece.window != window.hwnd);
        }
    }
}

/// Where the last word begins, with the space in front of it.
fn last_word(text: &str) -> usize {
    text.trim_end().char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_sentences_are_shown_short() {
        assert_eq!(shortened("Hallo Max"), "Hallo Max");
        assert_eq!(shortened("Ich komme heute erst um acht nach Hause"), "Ich komme heute erst um acht …");
    }

    #[test]
    fn a_space_goes_where_the_text_before_the_cursor_asks_for_one() {
        let ours = |text: &str| Piece { window: 1, field: "Nachricht".into(), text: text.into(), unseen: false };
        let typed = |seen: Option<&str>, last: Option<Piece>, text: &str| dictate::continued(&in_front_of_it(seen.map(str::to_string), last.as_ref(), "Nachricht"), text);
        assert_eq!(typed(Some("Hallo"), None, "Max"), (0, " Max".into()), "behind what the user typed");
        assert_eq!(typed(Some("Hallo "), Some(ours("Hallo")), "Max"), (0, "Max".into()), "the user typed the space already");
        assert_eq!(typed(None, Some(ours("Hallo Max.")), "Wie geht es dir?"), (0, " Wie geht es dir?".into()), "an app that doesn't tell");
        assert_eq!(typed(Some(""), Some(Piece { unseen: true, ..ours("Hallo Max.") }), "Wie geht es dir?"), (0, " Wie geht es dir?".into()), "Google Docs always looks empty");
        assert_eq!(typed(Some(""), Some(ours("Hallo Max.")), "Wie geht es dir?"), (0, "Wie geht es dir?".into()), "the user sent the message meanwhile");
        assert_eq!(typed(Some(""), Some(Piece { field: "Name".into(), ..ours("Max") }), "Berlin"), (0, "Berlin".into()), "the next field of a form");
        assert_eq!(typed(Some("Hallo Max."), Some(ours("\n")), "Wie geht es dir?"), (0, "Wie geht es dir?".into()), "a new line");
        assert_eq!(typed(None, Some(Piece { field: "A1".into(), ..ours("5") }), "7"), (0, "7".into()), "the next cell of a table");
        assert_eq!(typed(None, None, "Hallo"), (0, "Hallo".into()));
    }

    #[test]
    fn only_what_nova_wrote_is_taken_back() {
        assert!(still_there(None, "Hallo Max"), "an app that doesn't tell");
        assert!(still_there(Some("Hallo Max"), "Hallo Max"));
        assert!(still_there(Some("ein. „Hallo\u{a0}Max“"), " \"Hallo Max\""), "quotes and spaces as the program likes them");
        assert!(still_there(Some("mme heute erst um acht."), " Ich komme heute erst um acht."), "only the end of it is looked at");
        assert!(!still_there(Some("Hallo Max und Moritz"), "Hallo Max"), "the user typed on");
        assert!(still_there(Some(""), "Hallo Max"), "nothing there, nothing lost");
        let piece = |field: &str, text: &str| Piece { window: 1, field: field.into(), text: text.into(), unseen: false };
        let dictation = Dictation { pieces: vec![piece("Nachricht", "Hallo Max"), piece("Nachricht", "\n")] };
        assert!(dictation.untouched(1, "Nachricht", Some("Hallo Max\n")));
        assert!(!dictation.untouched(1, "Nachricht", Some("Hallo Max\nund Moritz")), "written on behind the new line");
        assert!(dictation.untouched(1, "Nachricht", None));
        assert!(!dictation.untouched(1, "Betreff", None), "another field");
        assert!(dictation.untouched(1, "Seite 2", Some("Hallo Max\n")), "Word calls each page something else");
        assert_eq!((last_word(" Hallo Max."), last_word("Hallo"), last_word("\n")), (6, 0, 0));
    }

    #[test]
    fn a_dictated_name_of_a_program_is_known_in_pieces_too() {
        let piece = |window: isize, text: &str| Piece { window, field: String::new(), text: text.into(), unseen: false };
        assert!(Dictation { pieces: vec![piece(1, "start"), piece(1, ".bat")] }.names_a_program(1));
        assert!(!Dictation { pieces: vec![piece(1, "start.bat"), piece(1, " ist der Name")] }.names_a_program(1));
        assert!(!Dictation { pieces: vec![piece(2, "start.bat"), piece(1, "Hallo Max")] }.names_a_program(1), "that was in another window");
        assert!(!Dictation { pieces: vec![piece(1, "start.bat"), piece(1, "\n"), piece(1, "Hallo")] }.names_a_program(1), "in a line before");
        assert!(!Dictation::default().names_a_program(1));
    }

    #[test]
    fn a_command_line_is_known_wherever_it_is() {
        assert!(is_command_line("main.rs – Visual Studio Code (code)", "Terminal 1, bash"));
        assert!(!is_command_line("main.rs – Visual Studio Code (code)", "main.rs, Editor Group 1"));
        assert!(!is_command_line("terminal.rs – Visual Studio Code (code)", "terminal.rs, Editor Group 1"));
        assert!(enter_may_start(Cursor::Unknown, "main.rs – Visual Studio Code (code)"));
        assert!(!enter_may_start(Cursor::Field, "main.rs – Visual Studio Code (code)"));
        assert!(!enter_may_start(Cursor::Unknown, "Brief (winword)"));
        assert!(enter_may_start(Cursor::Field, "Downloads (explorer)"), "the address bar runs what stands in it");
        assert!(is_command_line("server (putty)", ""));
        assert!(!is_command_line("Terminalplan – Editor (notepad)", "Texteditor"));
        assert!(!is_command_line("Chat (discord)", "Nachricht an #terminal"));
    }

    /// A dictation from the first phrase to the last, in Windows' own editor with a file of its own.
    #[cfg(windows)]
    #[test]
    #[ignore = "dictates into a real editor window"]
    fn dictates_into_a_real_editor() {
        let name = format!("nova-dictation-{}", std::process::id());
        let file = std::env::temp_dir().join(format!("{name}.txt"));
        std::fs::write(&file, "").unwrap();
        std::process::Command::new("notepad.exe").arg(&file).spawn().unwrap();
        let ours = || front_window().filter(|w| w.label.contains(&name));
        let until = Instant::now() + Duration::from_secs(8);
        while ours().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(500));
        let mut memory = Hands { writing: Some(Dictation::default()), ..Hands::default() };
        let mut say = |said: &str| {
            assert!(ours().is_some(), "the test's own window is in front");
            let since = Instant::now();
            let did = crate::shell::with_com(false, || note(&mut memory, dictate::dictated(said)));
            println!("{said:50} {did:?} in {:?}; before the cursor: {:?}", since.elapsed(), crate::shell::with_com(false, || Ok(pc::before_cursor(BEFORE, PATIENCE))));
        };
        for said in ["Liebe Frau Müller, neue Zeile, vielen Dank für Ihre Nachricht.", "Kommen Sie morgen.", "Fragezeichen.", "Bitte rufen Sie mich später an.", "Lösch das.", "Ich gehe in den.", "Supermarkt am Rathaus.", "Lösch das letzte Wort.", "Neue Zeile.", "Viele Grüße"] {
            say(said);
        }
        let window = ours().unwrap();
        pc::send_input(&window, &[pc::parse_combo("ctrl+s").unwrap()], 1, None).unwrap();
        std::thread::sleep(Duration::from_millis(900));
        let saved = std::fs::read(&file).unwrap();
        pc::window_action(&window, pc::WindowVerb::Close).unwrap();
        // Older editors save in Windows' own alphabet.
        let saved = String::from_utf8(saved).unwrap_or_else(|e| e.into_bytes().iter().map(|b| char::from(*b)).collect()).replace("\r\n", "\n").replace('\r', "\n");
        let _ = std::fs::remove_file(&file);
        assert_eq!(saved, "Liebe Frau Müller,\nvielen Dank für Ihre Nachricht. Kommen Sie morgen? Ich gehe in den Supermarkt am\nViele Grüße");
    }
}
