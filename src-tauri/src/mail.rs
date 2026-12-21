//! Mail (NOVA 2.0): reading and answering the user's own mailboxes over IMAP and SMTP. Gmail
//! takes an app password, Proton comes through its Bridge on this PC.
//!
//! What holds everywhere in here: passwords are only in Windows Credential Manager; mails are
//! kept in memory, never on disk (drafts are the user's own words and are kept); a mail's text
//! never reaches a page as HTML; nothing leaves without `outbox`.

mod account;
pub mod commands;
mod compose;
#[cfg(test)]
mod fake;
mod html;
mod imap;
mod net;
mod outbox;
mod read;
mod smtp;
#[cfg(test)]
mod tests;
pub mod text;
pub mod tool;
mod watch;

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::storage::Database;
pub use account::Tone;
use account::{Account, Kind};
use compose::Draft;
use imap::{on_server, Filter, Found, Mailbox, Mark, Place, Spot, LONG, QUICK};
use net::Fault;
use outbox::{Going, Outbox, Problem, Ticket, SECOND_THOUGHTS};
use read::{Head, Opened, Person};
pub use watch::start;

/// Something in the mailboxes changed; pages ask again.
const EVENT_CHANGED: &str = "mail://changed";
/// A mail on its way out took its next step.
const EVENT_OUTBOX: &str = "mail://outbox";
const PAGE: u32 = 40;
/// The tests don't wait that long.
const LEAVES_AFTER: Duration = if cfg!(test) { Duration::from_millis(1_200) } else { SECOND_THOUGHTS };

/// A mail NOVA has shown. Pages and the assistant name mails only by these ids.
#[derive(Clone)]
struct Known {
    account: String,
    place: Place,
    spot: Spot,
    head: Arc<Head>,
}

/// Where moved mails came from, so they can go back.
struct Moved {
    account: String,
    from: String,
    to: String,
    message_id: String,
}

#[derive(Default)]
pub struct MailState {
    boxes: Mutex<HashMap<String, Arc<Mailbox>>>,
    known: Mutex<HashMap<String, Known>>,
    moved: Mutex<HashMap<String, Moved>>,
    /// Files saved from mails, by the id handed out for "show in folder".
    saved: Mutex<HashMap<String, std::path::PathBuf>>,
    outbox: Outbox,
    /// Each click on a mail counts up: an older one still waiting gives way.
    opening: AtomicU64,
    searching: AtomicU64,
    widget: Mutex<Option<(Instant, commands::Widget)>>,
    /// A mail the page should open as soon as it is there.
    to_show: Mutex<Option<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A line in the list.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub id: String,
    pub account: String,
    pub from: Person,
    /// For sent mails: who got them.
    pub to: Vec<String>,
    pub subject: String,
    pub snippet: String,
    pub date: i64,
    pub unread: bool,
    pub starred: bool,
    pub answered: bool,
    pub attachments: bool,
    pub bulk: bool,
}

/// A mailbox that couldn't be read, next to those that could.
#[derive(Debug, Clone, Serialize)]
pub struct Trouble {
    pub account: String,
    pub address: String,
    pub text: String,
    /// The password was refused: it has to be entered again.
    pub login: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Listing {
    pub rows: Vec<Row>,
    /// Per account, where its next page starts.
    pub next: HashMap<String, u32>,
    pub unread: u32,
    pub troubles: Vec<Trouble>,
}

fn state<R: Runtime>(app: &AppHandle<R>) -> tauri::State<'_, MailState> {
    app.state::<MailState>()
}

pub fn accounts<R: Runtime>(app: &AppHandle<R>) -> Vec<Account> {
    account::load(&app.state::<Database>()).accounts
}

fn account_of<R: Runtime>(app: &AppHandle<R>, id: &str) -> Result<Account, String> {
    accounts(app).into_iter().find(|account| account.id == id).ok_or_else(|| "Dieses Postfach ist nicht mehr eingerichtet.".into())
}

impl MailState {
    fn mailbox(&self, account: &Account) -> Arc<Mailbox> {
        let target = account.secret_target();
        lock(&self.boxes).entry(account.id.clone()).or_insert_with(|| Arc::new(Mailbox::new(Box::new(move || crate::credentials::get(&target).ok().flatten())))).clone()
    }

    fn known(&self, id: &str) -> Result<Known, String> {
        lock(&self.known).get(id).cloned().ok_or_else(|| "Diese Mail kennt NOVA gerade nicht. Lad die Liste neu.".into())
    }

    /// Hands out ids for mails. The same mail always gets the same one.
    fn rows(&self, account: &str, place: Place, found: Vec<Found>) -> Vec<Row> {
        use sha2::{Digest, Sha256};
        let mut known = lock(&self.known);
        if known.len() > 20_000 {
            known.clear();
        }
        found
            .into_iter()
            .map(|Found { spot, head, flags }| {
                let hash = Sha256::digest(format!("{account}\n{}\n{}\n{}", spot.folder, spot.validity, spot.uid));
                let id: String = hash.iter().take(9).map(|b| format!("{b:02x}")).collect();
                let row = Row {
                    id: id.clone(),
                    account: account.into(),
                    from: head.from.clone(),
                    to: head.to.iter().take(4).map(|p| p.called().to_string()).collect(),
                    subject: head.subject.clone(),
                    snippet: head.snippet.clone(),
                    date: head.date,
                    unread: !flags.seen,
                    starred: flags.starred,
                    answered: flags.answered,
                    attachments: head.attachments,
                    bulk: head.bulk,
                };
                known.insert(id, Known { account: account.into(), place, spot, head });
                row
            })
            .collect()
    }
}

/// The accounts a question is about: one, or all of them.
fn asked<R: Runtime>(app: &AppHandle<R>, account: Option<&str>) -> Result<Vec<Account>, String> {
    match account {
        Some(id) => Ok(vec![account_of(app, id)?]),
        None => Ok(accounts(app)),
    }
}

fn trouble(account: &Account, fault: &Fault) -> Trouble {
    Trouble { account: account.id.clone(), address: account.address.clone(), text: fault.say(account.kind), login: *fault == Fault::Login }
}

/// A page of each asked mailbox, all at the same time. One that fails doesn't hide the rest.
async fn list<R: Runtime>(app: &AppHandle<R>, account: Option<&str>, place: Place, filter: Filter, from: &HashMap<String, u32>, most: u32) -> Result<Listing, String> {
    let later = !from.is_empty();
    let jobs: Vec<_> = asked(app, account)?
        .into_iter()
        .filter(|account| !later || from.contains_key(&account.id))
        .map(|account| {
            let (mailbox, skip) = (state(app).mailbox(&account), from.get(&account.id).copied().unwrap_or(0));
            tauri::async_runtime::spawn(async move {
                let page = on_server!(mailbox, &account, LONG, live => live.page(&mailbox.cache, place, filter, skip, most));
                (account, page)
            })
        })
        .collect();
    let mut listing = Listing::default();
    for job in jobs {
        let Ok((account, page)) = job.await else { continue };
        match page {
            Ok(page) => {
                listing.unread += page.unread.unwrap_or(0);
                if let Some(next) = page.next {
                    listing.next.insert(account.id.clone(), next);
                }
                listing.rows.extend(state(app).rows(&account.id, place, page.found));
            }
            Err(fault) => listing.troubles.push(trouble(&account, &fault)),
        }
    }
    listing.rows.sort_by_key(|row| std::cmp::Reverse(row.date));
    Ok(listing)
}

async fn search<R: Runtime>(app: &AppHandle<R>, account: Option<&str>, words: &str, most: usize) -> Result<Listing, String> {
    let jobs: Vec<_> = asked(app, account)?
        .into_iter()
        .map(|account| {
            let (mailbox, words) = (state(app).mailbox(&account), words.to_string());
            tauri::async_runtime::spawn(async move {
                let found = on_server!(mailbox, &account, LONG, live => live.look_for(&mailbox.cache, &words, most));
                (account, found)
            })
        })
        .collect();
    let mut listing = Listing::default();
    for job in jobs {
        let Ok((account, found)) = job.await else { continue };
        match found {
            Ok(found) => listing.rows.extend(state(app).rows(&account.id, Place::Archive, found)),
            Err(fault) => listing.troubles.push(trouble(&account, &fault)),
        }
    }
    listing.rows.sort_by_key(|row| std::cmp::Reverse(row.date));
    Ok(listing)
}

struct Whole {
    account: Account,
    known: Known,
    mail: Opened,
    raw: Arc<Vec<u8>>,
    flags: imap::Flags,
    /// Only its beginning was fetched, because it is huge.
    cut: bool,
}

/// Fetches a whole mail. It stays unread: only the page marks it, when the user sees it.
/// `still_wanted` is asked once the connection is free.
async fn whole<R: Runtime>(app: &AppHandle<R>, id: &str, still_wanted: impl Fn() -> bool) -> Result<Whole, String> {
    let known = state(app).known(id)?;
    let account = account_of(app, &known.account)?;
    let mailbox = state(app).mailbox(&account);
    let (raw, flags, cut) = on_server!(mailbox, &account, LONG, live => async {
        if !still_wanted() {
            return Err(Fault::Superseded);
        }
        live.raw(&mailbox.cache, &known.spot).await
    })
    .map_err(|fault: Fault| fault.say(account.kind))?;
    let mail = read::open(&raw).ok_or("Diese Mail lässt sich nicht lesen.")?;
    Ok(Whole { account, known, mail, raw, flags, cut })
}

async fn mark<R: Runtime>(app: &AppHandle<R>, account: &str, spot: &Spot, mark: Mark, on: bool) -> Result<(), String> {
    let account = account_of(app, account)?;
    let mailbox = state(app).mailbox(&account);
    on_server!(mailbox, &account, QUICK, live => live.mark(spot, mark, on)).map_err(|fault| fault.say(account.kind))
}

fn changed<R: Runtime>(app: &AppHandle<R>) {
    changed_by(app, "all");
}

/// `what` is "mark" when the page marked a mail: it knows that already and doesn't ask again.
fn changed_by<R: Runtime>(app: &AppHandle<R>, what: &str) {
    *lock(&state(app).widget) = None;
    let _ = app.emit(EVENT_CHANGED, what);
}

// ---------------------------------------------------------------------------
// Sending
// ---------------------------------------------------------------------------

/// Starts the ten seconds for a confirmed letter. This is the only caller of `smtp::send`.
fn send<R: Runtime>(app: &AppHandle<R>, ticket: &str) -> Result<Going, String> {
    let db = app.state::<Database>();
    let ticket = state(app).outbox.redeem(&db, ticket)?;
    let begun = state(app).outbox.begin(&db, ticket, LEAVES_AFTER);
    let going = begun.going.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let app = &handle;
        let deliver = |account: Account, letter: compose::Letter| async move {
            let kind = account.kind;
            let mailbox = state(app).mailbox(&account);
            let work = move || {
                let password = mailbox.password().ok_or(smtp::Failure { fault: Fault::Login, unsure: false })?;
                smtp::send(&account, &password, &letter)
            };
            match tauri::async_runtime::spawn_blocking(work).await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(failure)) if failure.unsure => Err(Problem(compose::UNSURE.into())),
                Ok(Err(failure)) => Err(Problem(failure.fault.say(kind))),
                Err(_) => Err(Problem(compose::UNSURE.into())),
            }
        };
        let tell = |going: &Going| {
            let _ = app.emit(EVENT_OUTBOX, going);
        };
        let (mail, db) = (state(app), app.state::<Database>());
        if let Some(sent) = mail.outbox.run(&db, begun, tell, deliver).await {
            after_sending(app, sent).await;
        }
    });
    Ok(going)
}

/// Tidies up in the mailbox once a mail is out. None of it matters enough to bother the user.
async fn after_sending<R: Runtime>(app: &AppHandle<R>, sent: Ticket) {
    let account = &sent.account;
    let mailbox = state(app).mailbox(account);
    if let Some(spot) = sent.draft.answers.as_ref().and_then(|answers| answers.spot.clone()) {
        let _ = on_server!(mailbox, account, QUICK, live => live.mark(&spot, Mark::Answered, true));
    }
    drop_copy(app, account, &sent.draft).await;
    // Gmail and Proton file what they send on their own.
    if account.kind == Kind::Other {
        let folder: Result<String, Fault> = on_server!(mailbox, account, QUICK, live => async { live.folder(Place::Sent) });
        if let Ok(folder) = folder {
            let _ = on_server!(mailbox, account, QUICK, live => live.append(&folder, "(\\Seen)", &sent.letter.raw));
        }
    }
    changed(app);
}

/// Keeps a draft in the mailbox's own drafts folder too, so it is there on the phone. Only
/// when that works without asking; the draft on this PC is the one that counts.
async fn keep_copy<R: Runtime>(app: &AppHandle<R>, draft: Draft) {
    let Ok(account) = account_of(app, &draft.account) else { return };
    let mailbox = state(app).mailbox(&account);
    let Ok((message_id, raw)) = compose::unfinished(&account, &draft) else { return };
    let folder: Result<Option<String>, Fault> = on_server!(mailbox, &account, QUICK, live => async { Ok(live.drafts()) });
    let Ok(Some(folder)) = folder else { return };
    if on_server!(mailbox, &account, QUICK, live => live.append(&folder, "(\\Seen \\Draft)", &raw)).is_err() {
        return;
    }
    drop_copy(app, &account, &draft).await;
    let db = app.state::<Database>();
    // The user may have gone on writing or sent it meanwhile.
    match compose::load(&db, &draft.id) {
        Some(now) if now.state == compose::State::Draft => {
            let _ = compose::store(&db, &Draft { copy: Some(message_id), ..now });
        }
        _ => drop_copy(app, &account, &Draft { copy: Some(message_id), ..draft }).await,
    }
}

/// Moves the mailbox's copy of a draft to the trash.
async fn drop_copy<R: Runtime>(app: &AppHandle<R>, account: &Account, draft: &Draft) {
    let Some(copy) = &draft.copy else { return };
    let mailbox = state(app).mailbox(account);
    let _: Result<(), Fault> = on_server!(mailbox, account, QUICK, live => async {
        let (Some(folder), Ok(trash)) = (live.drafts(), live.folder(Place::Trash)) else { return Ok(()) };
        for spot in live.with_message_id(&folder, copy).await? {
            live.move_to(&spot, &trash).await?;
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------
// What the AI gets to see
// ---------------------------------------------------------------------------

pub fn one_line(text: &str) -> String {
    text::one_line(text)
}

/// One mail as text for the AI: who, when, what, where its links really lead, and what is
/// fishy about it. What the sender hid from the reader isn't in there.
pub async fn for_ai<R: Runtime>(app: &AppHandle<R>, id: &str, most: usize) -> Result<String, String> {
    let opened = whole(app, id, || true).await?;
    Ok(as_text(&opened.mail, opened.known.head.date, most))
}

fn as_text(mail: &Opened, date: i64, most: usize) -> String {
    let people = |list: &[Person]| list.iter().take(12).map(Person::full).collect::<Vec<_>>().join(", ");
    let mut lines = vec![format!("From: {}", mail.from.full()), format!("To: {}", people(&mail.to))];
    if !mail.cc.is_empty() {
        lines.push(format!("Cc: {}", people(&mail.cc)));
    }
    if !mail.reply_to.is_empty() {
        lines.push(format!("Answers go to: {}", people(&mail.reply_to)));
    }
    lines.push(format!("Date: {}", compose::local_date(date)));
    lines.push(format!("Subject: {}", mail.subject));
    let files: Vec<&str> = mail.attachments.iter().filter(|a| !a.inline).map(|a| a.name.as_str()).take(12).collect();
    if !files.is_empty() {
        lines.push(format!("Attachments (not opened): {}", files.join(", ")));
    }
    if mail.warnings.contains(&"name") {
        lines.push("Note: the sender's name pretends to be another address.".into());
    }
    if mail.warnings.contains(&"unproven") {
        lines.push("Note: the mail provider could not confirm that it really comes from this sender.".into());
    }
    format!("{}\n\n{}", lines.join("\n"), text::cut(&html::to_text(&mail.body, true, true), most))
}

/// An unread mail, shortened for the overview.
pub struct Brief {
    pub id: String,
    pub from: String,
    pub subject: String,
    pub text: String,
}

/// The newest unread mails for the overview, and how many more there are.
pub async fn unread_for_ai<R: Runtime>(app: &AppHandle<R>, account: Option<&str>, most: usize) -> Result<(Vec<Brief>, u32), String> {
    let listing = list(app, account, Place::Inbox, Filter::Unread, &HashMap::new(), most as u32).await?;
    if let (true, Some(trouble)) = (listing.rows.is_empty(), listing.troubles.first()) {
        return Err(trouble.text.clone());
    }
    let mail = state(app);
    let briefs: Vec<Brief> = listing
        .rows
        .iter()
        .take(most)
        .filter_map(|row| {
            let head = mail.known(&row.id).ok()?.head;
            let bulk = if head.bulk { "\n(sent to many, a newsletter or similar)" } else { "" };
            let text = format!("From: {}\nDate: {}\nSubject: {}{bulk}\n\n{}", head.from.full(), compose::local_date(head.date), head.subject, head.start);
            Some(Brief { id: row.id.clone(), from: row.from.called().to_string(), subject: row.subject.clone(), text })
        })
        .collect();
    let more = listing.unread.saturating_sub(briefs.len() as u32);
    Ok((briefs, more))
}

/// What the AI needs to write in a draft.
pub struct About {
    pub name: String,
    pub to: String,
    pub text: String,
    pub answers: Option<String>,
    /// Beginnings of the user's last mails, when they want it to sound like them.
    pub samples: Vec<String>,
}

pub async fn draft_for_ai<R: Runtime>(app: &AppHandle<R>, id: &str, my_style: bool) -> Result<About, String> {
    let draft = compose::load(&app.state::<Database>(), id).ok_or("Diesen Entwurf gibt es nicht mehr.")?;
    let account = account_of(app, &draft.account)?;
    let samples = if my_style { samples(app, &account).await? } else { Vec::new() };
    // The signature is put below by itself.
    let own = draft.text.trim();
    let own = own.strip_suffix(account.signature.trim()).unwrap_or(own).trim().to_string();
    Ok(About { name: account.name, to: draft.to, text: own, answers: draft.answers.map(|a| text::cut(&a.text, 8_000)).filter(|t| !t.trim().is_empty()), samples })
}

async fn samples<R: Runtime>(app: &AppHandle<R>, account: &Account) -> Result<Vec<String>, String> {
    let sent = list(app, Some(&account.id), Place::Sent, Filter::All, &HashMap::new(), 12).await?;
    if let Some(trouble) = sent.troubles.first() {
        return Err(format!("NOVA kommt nicht an deine gesendeten Mails. {}", trouble.text));
    }
    let mail = state(app);
    let words: Vec<String> = sent.rows.iter().filter_map(|row| Some(mail.known(&row.id).ok()?.head.start.trim().to_string())).filter(|text| text.chars().count() > 40).take(3).collect();
    if words.is_empty() {
        return Err("NOVA findet keine gesendeten Mails, aus denen es deinen Stil lernen kann. Wähl einen anderen Ton.".into());
    }
    Ok(words)
}
