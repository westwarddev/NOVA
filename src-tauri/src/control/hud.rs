//! NOVA in games (1.13.1): the player sees what NOVA does and answers its questions without
//! leaving the game.
//!
//! - Minecraft with NOVA Bridge: status in the action bar above the hotbar, questions and
//!   answers in the chat (only on this PC, never sent to the server). Works in exclusive
//!   fullscreen too, because the game draws it itself.
//! - Every fullscreen game: the same in NOVA's overlay window (control::overlay), visible in
//!   borderless and windowed mode.
//! - Questions: F9 = Ja, F10 = Nein, as global keys only while NOVA asks in a game
//!   (agent::handle_call), so the game keeps those keys otherwise.
//!
//! Sending never blocks NOVA: it runs on its own thread, and a game without the bridge just
//! doesn't get it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

use super::bridge;

/// The running game's bridge, looked up at most every few seconds (it reads a folder and the process list).
static CACHE: Mutex<Option<(Instant, Option<bridge::Connection>)>> = Mutex::new(None);
/// The last action-bar text and when: the same status isn't sent again and again.
static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn connection() -> Option<bridge::Connection> {
    let mut cache = lock(&CACHE);
    if let Some((at, found)) = cache.as_ref() {
        if at.elapsed() < Duration::from_secs(5) {
            return found.clone();
        }
    }
    let found = bridge::registered().into_iter().next().map(|r| r.connection);
    *cache = Some((Instant::now(), found.clone()));
    found
}

/// Whether a Minecraft with NOVA Bridge is running (cheap after the first call).
pub fn minecraft_running() -> bool {
    connection().is_some()
}

/// Repeats within this time are dropped (status updates come in bursts).
fn fresh(text: &str) -> bool {
    let mut last = lock(&LAST);
    if last.as_ref().is_some_and(|(at, said)| said == text && at.elapsed() < Duration::from_millis(1500)) {
        return false;
    }
    *last = Some((Instant::now(), text.to_string()));
    true
}

/// Shows a line in the game: `chat` for what should stay readable (questions, answers),
/// otherwise the action bar (what NOVA does right now).
pub fn say<R: Runtime>(app: &AppHandle<R>, text: &str, chat: bool) {
    let text = clip(text.trim(), if chat { 280 } else { 90 });
    if text.is_empty() || (!chat && !fresh(&text)) {
        return;
    }
    if crate::assistant::in_game(app) {
        super::overlay::status(app, Some(text.clone()));
    }
    std::thread::spawn(move || {
        if let Some(connection) = connection() {
            let _ = bridge::call(&connection, "hud", serde_json::json!({ "text": text, "chat": chat }));
        }
    });
}

/// NOVA is done: the status in NOVA's overlay goes (the game's action bar fades by itself).
pub fn done<R: Runtime>(app: &AppHandle<R>) {
    super::overlay::status(app, None);
    *lock(&LAST) = None;
}

/// Short enough for the action bar or a chat line, cut at a word.
pub fn clip(text: &str, max: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max {
        return single;
    }
    let cut: String = single.chars().take(max).collect();
    let at = cut.rfind(' ').filter(|&i| i > max / 2).unwrap_or(cut.len());
    format!("{}…", cut[..at].trim_end_matches([',', '.', ';', ':']))
}

/// The player is in a game right now: a fullscreen one, or Minecraft with NOVA Bridge in front.
pub fn playing<R: Runtime>(app: &AppHandle<R>) -> bool {
    crate::assistant::in_game(app) || (minecraft_running() && super::minecraft::find_window().is_ok_and(|(_, _, front)| front))
}

/// What NOVA does right now, in the game's action bar (only while the player is in a game).
pub fn doing<R: Runtime>(app: &AppHandle<R>, what: &str) {
    if playing(app) {
        say(app, what, false);
    }
}

/// NOVA's answer as a chat line in the game.
pub fn reply<R: Runtime>(app: &AppHandle<R>, text: &str) {
    if playing(app) && !text.trim().is_empty() {
        say(app, text, true);
    }
    done(app);
}

/// A question in the game; F9/F10 answer it while it is open.
pub fn ask<R: Runtime>(app: &AppHandle<R>, title: &str) {
    let line = question(title);
    say(app, &line, true);
    // NOVA's overlay shows the question whole: nobody presses F9 for half a sentence.
    if crate::assistant::in_game(app) {
        super::overlay::status(app, Some(line));
    }
    answer_keys(app, true);
}

pub fn answered<R: Runtime>(app: &AppHandle<R>, approved: bool) {
    answer_keys(app, false);
    say(app, if approved { "Ja, mache ich." } else { "Okay, lasse ich." }, false);
}

/// F9 = Ja, F10 = Nein: registered only while NOVA asks, so the game keeps the keys otherwise.
pub fn answer_keys<R: Runtime>(app: &AppHandle<R>, on: bool) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let shortcuts = app.global_shortcut();
    for key in ["F9", "F10"] {
        let registered = shortcuts.is_registered(key);
        if on && !registered {
            if let Err(error) = shortcuts.register(key) {
                eprintln!("[NOVA] {key} for answers in games: {error}");
            }
        } else if !on && registered {
            let _ = shortcuts.unregister(key);
        }
    }
}

/// Which answer a pressed global key means (None: not one of NOVA's answer keys).
pub fn answer_key(shortcut: &tauri_plugin_global_shortcut::Shortcut) -> Option<bool> {
    use tauri_plugin_global_shortcut::{Code, Modifiers};
    if shortcut.matches(Modifiers::empty(), Code::F9) {
        Some(true)
    } else if shortcut.matches(Modifiers::empty(), Code::F10) {
        Some(false)
    } else {
        None
    }
}

pub fn answer<R: Runtime>(app: &AppHandle<R>, approved: bool) {
    if !crate::agent::answer_pending(app, approved) {
        answer_keys(app, false);
    }
}

/// The question as the game shows it.
pub fn question(title: &str) -> String {
    format!("NOVA fragt: {title} — F9 = Ja, F10 = Nein")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_fit_the_game() {
        assert_eq!(clip("  Fälle   3 Bäume  ", 90), "Fälle 3 Bäume");
        let long = "Ich habe dir einen Crafting Table gecraftet und zwei Stöcke, weil du noch keine hattest, und jetzt geht es weiter";
        let short = clip(long, 60);
        assert!(short.chars().count() <= 61 && short.ends_with('…') && !short.contains("  "));
        assert_eq!(question("Datei löschen"), "NOVA fragt: Datei löschen — F9 = Ja, F10 = Nein");
    }

    #[test]
    fn the_same_status_isnt_sent_twice_at_once() {
        assert!(fresh("NOVA denkt nach"));
        assert!(!fresh("NOVA denkt nach"));
        assert!(fresh("Fälle Bäume"));
    }
}
