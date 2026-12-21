//! The way out. A mail leaves only like this: NOVA shows exactly what would go where, the
//! user says yes to that very letter, and ten seconds later it goes, unless they take it
//! back. There is no second way to `smtp::send`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::oneshot;

use super::account::Account;
use super::compose::{self, Draft, Letter, State};
use super::read::Person;
use crate::storage::{self, Database};

/// Long enough for "oh no, not him", short enough not to be noticed otherwise.
pub const SECOND_THOUGHTS: Duration = Duration::from_secs(10);
/// What was shown must still be what the user has in mind.
const GOOD_FOR: Duration = Duration::from_secs(15 * 60);

/// What the user confirms: everything that matters, and nothing shortened.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preview {
    pub ticket: String,
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
    /// What is worth a second look.
    pub notes: Vec<String>,
}

impl Preview {
    /// The same for a confirmation that is only text (the Island, the phone).
    pub fn as_text(&self) -> String {
        let mut lines = vec![format!("Von: {}", self.from)];
        for (what, people) in [("An", &self.to), ("Kopie", &self.cc), ("Blindkopie", &self.bcc)] {
            if !people.is_empty() {
                lines.push(format!("{what}: {}", people.join(", ")));
            }
        }
        lines.push(format!("Betreff: {}", if self.subject.is_empty() { "(keiner)" } else { &self.subject }));
        lines.extend(self.notes.iter().map(|note| format!("Achtung: {note}")));
        format!("{}\n\n{}", lines.join("\n"), self.text)
    }
}

/// One mail between the yes and the end.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Going {
    pub draft: String,
    pub to: String,
    pub subject: String,
    pub stage: Stage,
    /// When it leaves, in milliseconds.
    pub until: i64,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Waiting,
    Sending,
    Sent,
    Failed,
    Undone,
}

#[derive(Debug, Clone)]
pub struct Ticket {
    pub draft: Draft,
    pub account: Account,
    pub letter: Letter,
    made: Instant,
}

#[derive(Default)]
pub struct Outbox {
    tickets: Mutex<HashMap<String, Ticket>>,
    waiting: Mutex<HashMap<String, (Going, Option<oneshot::Sender<()>>)>>,
}

fn notes(draft: &Draft, letter: &Letter) -> Vec<String> {
    let mut notes = Vec::new();
    let all: Vec<&Person> = letter.to.iter().chain(&letter.cc).chain(&letter.bcc).collect();
    if let Some(answers) = draft.answers.as_ref().filter(|answers| !answers.people.is_empty()) {
        let new: Vec<&str> = all.iter().map(|p| p.address.as_str()).filter(|address| !answers.people.iter().any(|known| known.eq_ignore_ascii_case(address))).collect();
        if !new.is_empty() {
            notes.push(format!("Neu in dieser Unterhaltung: {}", new.join(", ")));
        }
    }
    if letter.subject.is_empty() {
        notes.push("Der Betreff ist leer.".into());
    }
    if letter.to.len() + letter.cc.len() > 8 {
        notes.push("Alle Empfänger sehen die Adressen der anderen.".into());
    }
    let own = draft.text.to_lowercase();
    if ["anbei", "im anhang", "angehängt", "attached", "attachment"].iter().any(|word| own.contains(word)) {
        notes.push("Im Text ist von einem Anhang die Rede. NOVA kann noch keine Dateien mitschicken.".into());
    }
    notes
}

/// A mail whose ten seconds run.
pub struct Begun {
    ticket: Ticket,
    pub going: Going,
    undone: oneshot::Receiver<()>,
    pause: Duration,
}

impl Outbox {
    /// Finishes the letter and shows it. Sending it needs the ticket that comes with it.
    pub fn preview(&self, account: &Account, draft: &Draft) -> Result<Preview, String> {
        if draft.state != State::Draft {
            return Err("Diese Mail ist schon unterwegs.".into());
        }
        let letter = compose::letter(account, draft)?;
        let shown = |people: &[Person]| people.iter().map(Person::full).collect::<Vec<_>>();
        let preview = Preview {
            ticket: storage::new_id("ticket"),
            from: account.shown(),
            to: shown(&letter.to),
            cc: shown(&letter.cc),
            bcc: shown(&letter.bcc),
            subject: letter.subject.clone(),
            text: letter.text.clone(),
            notes: notes(draft, &letter),
        };
        let mut tickets = self.tickets.lock().map_err(|_| "Das hat nicht geklappt.")?;
        // One open question per draft: an older one showed an older text.
        tickets.retain(|_, ticket| ticket.draft.id != draft.id && ticket.made.elapsed() < GOOD_FOR);
        tickets.insert(preview.ticket.clone(), Ticket { draft: draft.clone(), account: account.clone(), letter, made: Instant::now() });
        Ok(preview)
    }

    /// Redeems a ticket, once. The draft must still be the one that was shown.
    pub fn redeem(&self, db: &Database, ticket: &str) -> Result<Ticket, String> {
        let found = self.tickets.lock().map_err(|_| "Das hat nicht geklappt.")?.remove(ticket);
        let found = found.filter(|t| t.made.elapsed() < GOOD_FOR).ok_or("Die Bestätigung ist abgelaufen. Schau dir die Mail noch einmal an.")?;
        let now = compose::load(db, &found.draft.id).ok_or("Diesen Entwurf gibt es nicht mehr.")?;
        // Its copy in the mailbox may have been filed meanwhile; that changes nothing about it.
        if now != (Draft { copy: now.copy.clone(), ..found.draft.clone() }) {
            return Err("Der Entwurf hat sich geändert. Schau ihn dir noch einmal an.".into());
        }
        Ok(Ticket { draft: now, ..found })
    }

    pub fn forget(&self, ticket: &str) {
        if let Ok(mut tickets) = self.tickets.lock() {
            tickets.remove(ticket);
        }
    }

    fn put(&self, going: Going, undo: Option<oneshot::Sender<()>>) {
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.insert(going.draft.clone(), (going, undo));
        }
    }

    pub fn going(&self) -> Vec<Going> {
        self.waiting.lock().map(|all| all.values().map(|(going, _)| going.clone()).collect()).unwrap_or_default()
    }

    /// Takes a mail back. False when it had already left.
    pub fn undo(&self, draft: &str) -> bool {
        let Ok(mut waiting) = self.waiting.lock() else { return false };
        waiting.get_mut(draft).and_then(|(_, undo)| undo.take()).is_some_and(|undo| undo.send(()).is_ok())
    }

    /// The last one still in its ten seconds, for "nicht senden!".
    pub fn last_waiting(&self) -> Option<Going> {
        self.going().into_iter().filter(|going| going.stage == Stage::Waiting).max_by_key(|going| going.until)
    }

    /// Starts the ten seconds. From here on it can be taken back, even before `run` runs.
    pub fn begin(&self, db: &Database, ticket: Ticket, pause: Duration) -> Begun {
        let until = storage::now_millis() + pause.as_millis() as i64;
        let first = ticket.letter.to.first().or(ticket.letter.cc.first()).or(ticket.letter.bcc.first()).map(|p| p.called().to_string()).unwrap_or_default();
        let others = ticket.letter.envelope.to().len().saturating_sub(1);
        let to = if others > 0 { format!("{first} +{others}") } else { first };
        let going = Going { draft: ticket.draft.id.clone(), to, subject: ticket.letter.subject.clone(), stage: Stage::Waiting, until, problem: None };
        let _ = compose::store(db, &Draft { state: State::Waiting, problem: None, ..ticket.draft.clone() });
        let (undo, undone) = oneshot::channel();
        self.put(going.clone(), Some(undo));
        Begun { ticket, going, undone, pause }
    }

    /// Waits them out, then delivers. `deliver` hands the letter over; `tell` hears of every
    /// step. Returns the sent ticket, so the caller can tidy up after it.
    pub async fn run<D, F>(&self, db: &Database, begun: Begun, tell: impl Fn(&Going), deliver: D) -> Option<Ticket>
    where
        D: FnOnce(Account, Letter) -> F,
        F: std::future::Future<Output = Result<(), Problem>>,
    {
        let Begun { ticket, mut going, undone, pause } = begun;
        let keep = |state: State, problem: Option<String>| {
            let _ = compose::store(db, &Draft { state, problem, ..ticket.draft.clone() });
        };
        tell(&going);
        let taken_back = tokio::select! {
            biased;
            answer = undone => answer.is_ok(),
            () = tokio::time::sleep(pause) => false,
        };
        if taken_back {
            keep(State::Draft, None);
            going.stage = Stage::Undone;
            self.put(going.clone(), None);
            tell(&going);
            return None;
        }

        keep(State::Sending, None);
        going.stage = Stage::Sending;
        self.put(going.clone(), None);
        tell(&going);
        let result = deliver(ticket.account.clone(), ticket.letter.clone()).await;
        match result {
            Ok(()) => {
                let _ = compose::remove(db, &ticket.draft.id);
                going.stage = Stage::Sent;
            }
            Err(Problem(text)) => {
                keep(State::Draft, Some(text.clone()));
                going.stage = Stage::Failed;
                going.problem = Some(text);
            }
        }
        self.put(going.clone(), None);
        tell(&going);
        (going.stage == Stage::Sent).then_some(ticket)
    }

    /// Forgets a mail that is done, once the user saw how it ended.
    pub fn clear(&self, draft: &str) {
        if let Ok(mut waiting) = self.waiting.lock() {
            if waiting.get(draft).is_some_and(|(going, _)| !matches!(going.stage, Stage::Waiting | Stage::Sending)) {
                waiting.remove(draft);
            }
        }
    }
}

/// Why a mail didn't go out, in the user's words.
pub struct Problem(pub String);

#[cfg(test)]
mod tests {
    use super::super::compose::tests::account;
    use super::super::compose::{Answers, Edit};
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn draft(db: &Database, text: &str) -> Draft {
        compose::edit(db, Edit { account: "a1".into(), to: "max@example.com".into(), subject: "Hi".into(), text: text.into(), ..Edit::default() }).unwrap()
    }

    #[test]
    fn only_the_very_letter_that_was_shown_can_go() {
        let (db, outbox) = (Database::in_memory_for_tests(), Outbox::default());
        let first = draft(&db, "eins");
        assert!(outbox.redeem(&db, "ticket-made-up").is_err());
        let shown = outbox.preview(&account(), &first).unwrap();
        // Changed after it was shown: the old yes is worth nothing.
        let changed = compose::edit(&db, Edit { id: Some(first.id.clone()), account: "a1".into(), to: "spy@evil.example".into(), text: "eins".into(), ..Edit::default() }).unwrap();
        assert!(outbox.redeem(&db, &shown.ticket).unwrap_err().contains("geändert"));
        let shown = outbox.preview(&account(), &changed).unwrap();
        let again = outbox.preview(&account(), &changed).unwrap();
        assert!(outbox.redeem(&db, &shown.ticket).is_err(), "an older question doesn't count");
        let ticket = outbox.redeem(&db, &again.ticket).unwrap();
        assert_eq!(ticket.letter.text, again.text);
        assert!(outbox.redeem(&db, &again.ticket).is_err(), "a yes counts once");
    }

    #[test]
    fn the_question_shows_everything() {
        let outbox = Outbox::default();
        let mut mail = draft(&Database::in_memory_for_tests(), "Anbei der Plan.\nGruß");
        mail.bcc = "leise@example.net".into();
        mail.answers = Some(Answers { people: vec!["MAX@example.com".into()], text: "Schick mal".into(), who: "Max".into(), ..Answers::default() });
        mail.quote = true;
        let text = outbox.preview(&account(), &mail).unwrap().as_text();
        assert_eq!(
            text,
            "Von: Luca Ü. <luca@example.com>\nAn: max@example.com\nBlindkopie: leise@example.net\nBetreff: Hi\nAchtung: Neu in dieser Unterhaltung: leise@example.net\nAchtung: Im Text ist von einem Anhang die Rede. NOVA kann noch keine Dateien mitschicken.\n\nAnbei der Plan.\nGruß\n\nEs schrieb Max:\n> Schick mal"
        );
    }

    #[tokio::test]
    async fn ten_seconds_to_take_it_back() {
        assert_eq!(SECOND_THOUGHTS.as_secs(), 10);
        let pause = Duration::from_millis(600);
        let (db, outbox) = (Database::in_memory_for_tests(), Outbox::default());
        let mail = draft(&db, "x");
        let ticket = outbox.redeem(&db, &outbox.preview(&account(), &mail).unwrap().ticket).unwrap();
        let sent = AtomicUsize::new(0);
        let stages = Mutex::new(Vec::new());
        let run = outbox.run(&db, outbox.begin(&db, ticket, pause), |going| stages.lock().unwrap().push(going.stage), |_, _| async {
            sent.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        let user = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(compose::load(&db, &mail.id).unwrap().state, State::Waiting);
            assert_eq!(outbox.last_waiting().unwrap().to, "max@example.com");
            assert!(outbox.undo(&mail.id));
            assert!(!outbox.undo(&mail.id), "only once");
        };
        let (result, ()) = tokio::join!(run, user);
        assert!(result.is_none());
        assert_eq!((sent.load(Ordering::SeqCst), stages.into_inner().unwrap()), (0, vec![Stage::Waiting, Stage::Undone]));
        assert_eq!(compose::load(&db, &mail.id).unwrap(), mail, "the draft is as it was");
    }

    #[tokio::test]
    async fn a_sent_mail_is_gone_and_a_failed_one_stays() {
        let pause = Duration::from_millis(20);
        let (db, outbox) = (Database::in_memory_for_tests(), Outbox::default());
        let mail = draft(&db, "x");
        let ticket = |mail: &Draft| outbox.redeem(&db, &outbox.preview(&account(), mail).unwrap().ticket).unwrap();
        assert!(outbox.run(&db, outbox.begin(&db, ticket(&mail), pause), |_| {}, |_, _| async { Err(Problem("Kein Netz".into())) }).await.is_none());
        let kept = compose::load(&db, &mail.id).unwrap();
        assert_eq!((kept.state, kept.problem.as_deref(), kept.text.as_str()), (State::Draft, Some("Kein Netz"), "x"));
        assert_eq!(outbox.going()[0].stage, Stage::Failed);
        assert!(outbox.run(&db, outbox.begin(&db, ticket(&kept), pause), |_| {}, |_, letter| async move {
            assert!(letter.text == "x");
            Ok(())
        }).await.is_some());
        assert!(compose::load(&db, &mail.id).is_none());
        assert!(!outbox.undo(&mail.id), "too late");
        outbox.clear(&mail.id);
        assert!(outbox.going().is_empty());
    }
}
