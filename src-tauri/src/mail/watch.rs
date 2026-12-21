//! New mail, if the user wants to hear about it: a look every few minutes, none while a game
//! or a film fills the screen. It also hangs up connections nobody needs any more.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use super::imap::{on_server, Filter, Found, Place, QUICK};
use super::text::cut;
use super::{account, changed, compose, lock, state};
use crate::storage::Database;

const ROUND: Duration = Duration::from_secs(60);
/// Every third round, and rarer after it failed a few times.
const EVERY: u32 = 3;
const RAREST: u32 = 30;

pub fn start<R: Runtime>(app: &AppHandle<R>) {
    compose::recover(&app.state::<Database>());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut seen = HashMap::new();
        let (mut wait, mut failed) = (1, 0);
        loop {
            tokio::time::sleep(ROUND).await;
            for mailbox in lock(&state(&app).boxes).values() {
                mailbox.rest();
            }
            wait -= 1;
            if wait > 0 {
                continue;
            }
            let prefs = account::load(&app.state::<Database>());
            if !prefs.notify || prefs.accounts.is_empty() {
                seen.clear();
                wait = 1;
                continue;
            }
            // A game has the PC to itself; what came in meanwhile is told right after it.
            if crate::assistant::fullscreen_in_front() {
                wait = 1;
                continue;
            }
            let ok = look(&app, &prefs.accounts, &mut seen).await;
            failed = if ok { 0 } else { failed + 1 };
            wait = pause(failed);
        }
    });
}

fn pause(failed: u32) -> u32 {
    (EVERY * 2u32.saturating_pow(failed.min(5))).min(RAREST)
}

/// Asks every mailbox once. True when at least one answered.
async fn look<R: Runtime>(app: &AppHandle<R>, accounts: &[account::Account], seen: &mut HashMap<String, (u32, u32)>) -> bool {
    let (mut answered, mut new) = (false, Vec::new());
    for account in accounts {
        let mailbox = state(app).mailbox(account);
        // Trying a refused password again and again gets accounts locked.
        if mailbox.refused.load(Ordering::Relaxed) {
            continue;
        }
        let Ok(page) = on_server!(mailbox, account, QUICK, live => live.page(&mailbox.cache, Place::Inbox, Filter::Unread, 0, 10)) else { continue };
        answered = true;
        new.extend(news(&mut *seen, &account.id, page.found));
    }
    if !new.is_empty() {
        changed(app);
        let (title, text) = words(&new, crate::island::prefs(app).hide_previews);
        if !crate::island::dock_notice(app, &title, &text) {
            crate::assistant::notify(app, &title, &text);
        }
    }
    answered
}

/// What came in since the last look. The first look only learns where things stand.
fn news(seen: &mut HashMap<String, (u32, u32)>, account: &str, found: Vec<Found>) -> Vec<Found> {
    let newest = found.iter().map(|f| f.spot.uid).max();
    let validity = found.first().map(|f| f.spot.validity);
    let Some((known_validity, last)) = seen.get(account).copied() else {
        seen.insert(account.into(), (validity.unwrap_or(0), newest.unwrap_or(0)));
        return Vec::new();
    };
    let (Some(newest), Some(validity)) = (newest, validity) else { return Vec::new() };
    // An empty inbox told no number series; a new series starts over without a fuss.
    if known_validity != validity && known_validity != 0 {
        seen.insert(account.into(), (validity, newest));
        return Vec::new();
    }
    seen.insert(account.into(), (validity, newest.max(last)));
    found.into_iter().filter(|f| f.spot.uid > last).collect()
}

fn words(new: &[Found], discreet: bool) -> (String, String) {
    let title = match new {
        [_] => "Neue Mail".to_string(),
        more => format!("{} neue Mails", more.len()),
    };
    match new {
        _ if discreet => (title, String::new()),
        [one] => (cut(one.head.from.called(), 60), cut(if one.head.subject.is_empty() { &one.head.snippet } else { &one.head.subject }, 120)),
        more => {
            let mut people: Vec<&str> = more.iter().map(|f| f.head.from.called()).collect();
            people.dedup();
            (title, cut(&format!("Von {}", people.join(", ")), 120))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::imap::{Flags, Spot};
    use super::super::read::{Head, Person};
    use super::*;

    fn mail(uid: u32, from: &str, subject: &str) -> Found {
        Found { spot: Spot { folder: "INBOX".into(), validity: 7, uid }, flags: Flags::default(), head: Arc::new(Head { from: Person { name: from.into(), address: "x@y.de".into() }, subject: subject.into(), snippet: "Erste Zeile".into(), ..Head::default() }) }
    }

    #[test]
    fn tells_only_what_is_new_and_each_mail_once() {
        let mut seen = HashMap::new();
        assert!(news(&mut seen, "a", vec![mail(5, "Max", "alt")]).is_empty(), "old mail is no news at the start");
        assert_eq!(news(&mut seen, "a", vec![mail(6, "Max", "neu"), mail(5, "Max", "alt")]).len(), 1);
        assert!(news(&mut seen, "a", vec![mail(6, "Max", "neu")]).is_empty());
        // Read on the phone, so nothing is unread: the mark stays where it was.
        assert!(news(&mut seen, "a", vec![]).is_empty());
        assert_eq!(news(&mut seen, "a", vec![mail(7, "Max", "x"), mail(5, "Max", "wieder ungelesen")]).len(), 1);
        // Starts with an empty inbox, then the first mail comes.
        assert!(news(&mut seen, "b", vec![]).is_empty());
        assert_eq!(news(&mut seen, "b", vec![mail(1, "Anna", "hallo")]).len(), 1);
        // Renumbered folder: no flood of old mails.
        let other = Found { spot: Spot { validity: 8, ..mail(90, "", "").spot }, ..mail(90, "Max", "x") };
        assert!(news(&mut seen, "a", vec![other]).is_empty());
    }

    #[test]
    fn says_it_briefly_and_discreetly_if_wanted() {
        assert_eq!(words(&[mail(1, "Max", "Treffen")], false), ("Max".into(), "Treffen".into()));
        assert_eq!(words(&[mail(1, "Max", "")], false).1, "Erste Zeile");
        assert_eq!(words(&[mail(1, "Max", "a"), mail(2, "Anna", "b")], false), ("2 neue Mails".into(), "Von Max, Anna".into()));
        assert_eq!(words(&[mail(1, "Max", "Treffen")], true), ("Neue Mail".into(), String::new()));
    }

    #[test]
    fn asks_rarer_while_nobody_answers() {
        assert_eq!([0, 1, 2, 3, 9].map(pause), [3, 6, 12, 24, 30]);
    }
}
