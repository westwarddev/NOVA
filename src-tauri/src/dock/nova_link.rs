//! The dock's widgets and NOVA itself: a question typed into the dock ("NOVA fragen") goes to
//! NOVA the way one typed into the island does, and NOVA's own pages (Aufgaben & Notizen,
//! Routinen) are one click away. Tasks, notes and routines themselves go through NOVA's own
//! commands (`productivity_load`, `task_save`, `automation_run` …), nothing of their own here.

use tauri::{AppHandle, Runtime, WebviewWindow};

type CommandResult<T> = Result<T, String>;

/// The longest question the dock takes in one go (as the island).
const MOST_TYPED: usize = 4_000;

/// A typed question, trimmed and bounded; never empty.
fn typed_question(text: &str) -> CommandResult<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Es gibt nichts zu senden".into());
    }
    Ok(text.chars().take(MOST_TYPED).collect())
}

/// NOVA's pages the dock may open: the route in the main window.
fn page_route(page: &str) -> Option<&'static str> {
    match page {
        "productivity" => Some("productivity"),
        "routines" => Some("routines"),
        _ => None,
    }
}

/// "NOVA fragen": what the user typed into the dock, as a request. It runs in NOVA's
/// conversation exactly like one typed into the island (the island shows it, and the dock's
/// card follows the same `island://assistant` updates); it also wakes an engine put to rest.
/// The user is looking at the dock, so never the voice-only turn a game gets.
#[tauri::command]
pub async fn dock_nova_ask<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, text: String) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let text = typed_question(&text)?;
    crate::assistant::wake_from_island(&app, crate::wake::Source::Typed, false, false, Some(text));
    Ok(())
}

/// One of NOVA's pages in its main window ("In NOVA öffnen"), without ending a conversation.
#[tauri::command]
pub async fn dock_nova_open<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, page: String) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let route = page_route(&page).ok_or("Diese Seite gibt es nicht")?;
    crate::desktop::open_main_at(&app, route, "");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_trimmed_bounded_and_never_empty() {
        assert_eq!(typed_question("  Wie wird das Wetter?  ").unwrap(), "Wie wird das Wetter?");
        assert!(typed_question(" \n\t ").is_err());
        assert!(typed_question("").is_err());
        assert_eq!(typed_question(&"ä".repeat(5_000)).unwrap().chars().count(), MOST_TYPED);
    }

    #[test]
    fn only_novas_own_pages_open() {
        assert_eq!(page_route("productivity"), Some("productivity"));
        assert_eq!(page_route("routines"), Some("routines"));
        assert_eq!(page_route("settings"), None);
        assert_eq!(page_route("../productivity"), None);
        assert_eq!(page_route(""), None);
    }
}
