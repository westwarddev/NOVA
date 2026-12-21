//! What the Mail page and the dock's widget may ask for. Every command looks at who asks
//! first; mails are named by the ids `MailState` handed out, files and links by their place
//! in such a mail.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::account::{self, Kind, Setup, Tone, BRIDGE_HOST, BRIDGE_IMAP, BRIDGE_SMTP, MOST_ACCOUNTS};
use super::compose::{self, Draft, Edit, State};
use super::html::{Block, Link};
use super::imap::{self, on_server, Filter, Mark, Place, QUICK};
use super::net::Fault;
use super::outbox::{Going, Preview};
use super::read::{self, Attachment, Person};
use super::text::one_line;
use super::{account_of, changed, list, lock, mark, search, smtp, state, whole, Listing, Moved, Row, Trouble, PAGE};
use crate::storage::{self, Database};

type CommandResult<T> = Result<T, String>;

fn only_main<R: Runtime>(window: &WebviewWindow<R>) -> CommandResult<()> {
    if window.label() == crate::desktop::MAIN_LABEL { Ok(()) } else { Err("Das geht nur in NOVAs Fenster.".into()) }
}

// ---------------------------------------------------------------------------
// Accounts
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct AccountView {
    id: String,
    kind: Kind,
    address: String,
    name: String,
    signature: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusView {
    accounts: Vec<AccountView>,
    notify: bool,
    tone: Tone,
    /// Whether an AI is set up, for summaries and drafts.
    ai: bool,
    /// Who gets to read a mail then: "Anthropic", "OpenAI", "Google".
    provider: Option<&'static str>,
}

fn status<R: Runtime>(app: &AppHandle<R>) -> StatusView {
    let prefs = account::load(&app.state::<Database>());
    let provider = crate::agent::mail::reader(app);
    StatusView {
        accounts: prefs.accounts.into_iter().map(|a| AccountView { id: a.id, kind: a.kind, address: a.address, name: a.name, signature: a.signature }).collect(),
        notify: prefs.notify,
        tone: prefs.tone,
        ai: provider.is_some(),
        provider,
    }
}

#[tauri::command]
pub async fn mail_status<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<StatusView> {
    only_main(&window)?;
    Ok(status(&app))
}

#[derive(Debug, Clone, Serialize)]
pub struct Bridge {
    imap: bool,
    smtp: bool,
}

/// Whether something that talks like a mail server listens on these ports of this PC.
#[tauri::command]
pub async fn mail_check_bridge<R: Runtime>(window: WebviewWindow<R>, imap: Option<u16>, smtp: Option<u16>) -> CommandResult<Bridge> {
    only_main(&window)?;
    let look = move || Bridge { imap: greets(imap.unwrap_or(BRIDGE_IMAP), b"* OK"), smtp: greets(smtp.unwrap_or(BRIDGE_SMTP), b"220") };
    tauri::async_runtime::spawn_blocking(look).await.map_err(|e| e.to_string())
}

fn greets(port: u16, hello: &[u8]) -> bool {
    let patience = Duration::from_millis(1_500);
    let Ok(address) = format!("{BRIDGE_HOST}:{port}").parse() else { return false };
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&address, patience) else { return false };
    let mut start = vec![0; hello.len()];
    stream.set_read_timeout(Some(patience)).is_ok() && stream.read_exact(&mut start).is_ok() && start == hello
}

/// Adds a mailbox, or replaces one with the same address. Only kept when reading and sending
/// both work. The password goes to Windows Credential Manager and nowhere else.
#[tauri::command]
pub async fn mail_account_add<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, setup: Setup) -> CommandResult<StatusView> {
    only_main(&window)?;
    let (mut account, password) = account::from_setup(setup)?;
    let known = super::accounts(&app);
    if !known.iter().any(|a| a.id == account.id) && known.len() >= MOST_ACCOUNTS {
        return Err(format!("Mehr als {MOST_ACCOUNTS} Postfächer gehen nicht."));
    }
    let live = imap::connect(&account, &password).await.map_err(|fault| fault.say(account.kind))?;
    account.imap_pin = live.seen_pin.clone();
    drop(live);
    let (asking, secret) = (account.clone(), password.clone());
    let sends = tauri::async_runtime::spawn_blocking(move || smtp::check(&asking, &secret)).await.map_err(|e| e.to_string())?;
    account.smtp_pin = sends.map_err(|fault| format!("Lesen klappt, Senden noch nicht. {}", fault.say(account.kind)))?;

    crate::credentials::set(&account.secret_target(), &password).map_err(|_| "Windows konnte das Passwort nicht sicher ablegen.".to_string())?;
    let db = app.state::<Database>();
    let mut prefs = account::load(&db);
    if let Some(before) = prefs.accounts.iter().find(|a| a.id == account.id) {
        account.signature = before.signature.clone();
    }
    prefs.accounts.retain(|a| a.id != account.id);
    lock(&state(&app).boxes).remove(&account.id);
    prefs.accounts.push(account);
    account::save(&db, &prefs)?;
    changed(&app);
    Ok(status(&app))
}

#[tauri::command]
pub async fn mail_account_update<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, name: String, signature: String) -> CommandResult<StatusView> {
    only_main(&window)?;
    let db = app.state::<Database>();
    let mut prefs = account::load(&db);
    let account = prefs.accounts.iter_mut().find(|a| a.id == id).ok_or("Dieses Postfach ist nicht mehr eingerichtet.")?;
    account.name = one_line(&name).chars().take(80).collect();
    account.signature = signature.replace("\r\n", "\n").trim().chars().take(1_000).collect();
    account::save(&db, &prefs)?;
    Ok(status(&app))
}

/// Forgets a mailbox: its password, its drafts on this PC and everything in memory. The mails
/// themselves stay where they are.
#[tauri::command]
pub async fn mail_account_remove<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<StatusView> {
    only_main(&window)?;
    let account = account_of(&app, &id)?;
    let db = app.state::<Database>();
    let drafts: Vec<Draft> = compose::all(&db).into_iter().filter(|d| d.account == id).collect();
    if drafts.iter().any(|d| d.state != State::Draft) {
        return Err("Aus diesem Postfach geht gerade noch eine Mail raus. Versuch es gleich noch einmal.".into());
    }
    let mut prefs = account::load(&db);
    prefs.accounts.retain(|a| a.id != id);
    account::save(&db, &prefs)?;
    crate::credentials::delete(&account.secret_target())?;
    for draft in drafts {
        compose::remove(&db, &draft.id)?;
    }
    let mail = state(&app);
    lock(&mail.boxes).remove(&id);
    lock(&mail.known).retain(|_, known| known.account != id);
    changed(&app);
    Ok(status(&app))
}

#[tauri::command]
pub async fn mail_settings_set<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, notify: bool, tone: Tone) -> CommandResult<StatusView> {
    only_main(&window)?;
    let db = app.state::<Database>();
    let prefs = account::Prefs { notify, tone, ..account::load(&db) };
    account::save(&db, &prefs)?;
    Ok(status(&app))
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Help {
    TwoStep,
    AppPassword,
    Bridge,
}

/// Opens the provider's own page for a step of the setup, in the browser.
#[tauri::command]
pub async fn mail_open_help<R: Runtime>(window: WebviewWindow<R>, page: Help) -> CommandResult<()> {
    only_main(&window)?;
    let url = match page {
        Help::TwoStep => "https://myaccount.google.com/signinoptions/two-step-verification",
        Help::AppPassword => "https://myaccount.google.com/apppasswords",
        Help::Bridge => "https://proton.me/mail/bridge",
    };
    open_in_browser(url.into()).await
}

async fn open_in_browser(url: String) -> CommandResult<()> {
    tauri::async_runtime::spawn_blocking(move || crate::shell::open_url(&url)).await.map_err(|e| e.to_string())?.map_err(|_| "Windows konnte die Seite nicht öffnen.".into())
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn mail_list<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, account: Option<String>, place: Place, filter: Filter, from: Option<HashMap<String, u32>>) -> CommandResult<Listing> {
    only_main(&window)?;
    list(&app, account.as_deref(), place, filter, &from.unwrap_or_default(), PAGE).await
}

#[tauri::command]
pub async fn mail_search<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, account: Option<String>, words: String) -> CommandResult<Listing> {
    only_main(&window)?;
    // Letters come in faster than servers answer: only the last search is worth asking for.
    let turn = state(&app).searching.fetch_add(1, Ordering::SeqCst) + 1;
    tokio::time::sleep(Duration::from_millis(250)).await;
    if state(&app).searching.load(Ordering::SeqCst) != turn {
        return Err("Überholt.".into());
    }
    search(&app, account.as_deref(), &words, 60).await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailView {
    id: String,
    account: String,
    place: Place,
    from: Person,
    reply_to: Vec<Person>,
    to: Vec<Person>,
    cc: Vec<Person>,
    subject: String,
    date: i64,
    blocks: Vec<Block>,
    /// Where the part quoted from earlier mails starts.
    quoted_from: Option<usize>,
    links: Vec<Link>,
    pictures: usize,
    trackers: usize,
    cut: bool,
    attachments: Vec<Attachment>,
    warnings: Vec<&'static str>,
    unread: bool,
    starred: bool,
}

#[tauri::command]
pub async fn mail_open<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<MailView> {
    only_main(&window)?;
    let turn = state(&app).opening.fetch_add(1, Ordering::SeqCst) + 1;
    let handle = app.clone();
    let opened = whole(&app, &id, move || state(&handle).opening.load(Ordering::SeqCst) == turn).await?;
    let mail = opened.mail;
    Ok(MailView {
        id,
        account: opened.account.id,
        place: opened.known.place,
        from: mail.from,
        reply_to: mail.reply_to,
        to: mail.to,
        cc: mail.cc,
        subject: mail.subject,
        date: opened.known.head.date,
        quoted_from: read::quoted_from(&mail.body),
        blocks: mail.body.blocks,
        links: mail.body.links,
        pictures: mail.body.pictures,
        trackers: mail.body.trackers,
        cut: mail.body.cut || opened.cut,
        attachments: mail.attachments,
        warnings: mail.warnings,
        unread: !opened.flags.seen,
        starred: opened.flags.starred,
    })
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Read,
    Starred,
}

#[tauri::command]
pub async fn mail_mark<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, what: What, on: bool) -> CommandResult<()> {
    only_main(&window)?;
    let known = state(&app).known(&id)?;
    let flag = match what {
        What::Read => Mark::Seen,
        What::Starred => Mark::Starred,
    };
    mark(&app, &known.account, &known.spot, flag, on).await?;
    super::changed_by(&app, "mark");
    Ok(())
}

/// Moves a mail: to the archive, to the trash (never away for good) or back to the inbox.
/// The answer takes it back, as long as the mail can be found again.
#[tauri::command]
pub async fn mail_move<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, to: Place) -> CommandResult<Option<String>> {
    only_main(&window)?;
    if to == Place::Sent {
        return Err("Dorthin lässt sich nichts verschieben.".into());
    }
    let known = state(&app).known(&id)?;
    let account = account_of(&app, &known.account)?;
    let mailbox = state(&app).mailbox(&account);
    let target = on_server!(mailbox, &account, QUICK, live => async {
        let target = live.folder(to)?;
        live.move_to(&known.spot, &target).await?;
        Ok(target)
    })
    .map_err(|fault: Fault| fault.say(account.kind))?;
    changed(&app);
    if known.head.message_id.is_empty() || target == known.spot.folder {
        return Ok(None);
    }
    let undo = storage::new_id("moved");
    let mail = state(&app);
    let mut moved = lock(&mail.moved);
    if moved.len() > 200 {
        moved.clear();
    }
    moved.insert(undo.clone(), Moved { account: account.id, from: known.spot.folder, to: target, message_id: known.head.message_id.clone() });
    Ok(Some(undo))
}

#[tauri::command]
pub async fn mail_move_undo<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, undo: String) -> CommandResult<()> {
    only_main(&window)?;
    let moved = lock(&state(&app).moved).remove(&undo).ok_or("Das lässt sich nicht mehr zurückholen.")?;
    let account = account_of(&app, &moved.account)?;
    let mailbox = state(&app).mailbox(&account);
    on_server!(mailbox, &account, QUICK, live => async {
        let there = live.with_message_id(&moved.to, &moved.message_id).await?;
        live.move_to(there.first().ok_or(Fault::Gone)?, &moved.from).await
    })
    .map_err(|fault: Fault| fault.say(account.kind))?;
    changed(&app);
    Ok(())
}

// ---------------------------------------------------------------------------
// What hangs on a mail, and where its links lead
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct Saved {
    /// For "show in folder".
    id: String,
    name: String,
}

/// Saves an attachment to Downloads. NOVA never opens it.
#[tauri::command]
pub async fn mail_attachment_save<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, index: usize) -> CommandResult<Saved> {
    only_main(&window)?;
    let opened = whole(&app, &id, || true).await?;
    if opened.cut {
        return Err("Diese Mail ist zu groß für NOVA. Hol dir den Anhang auf der Seite deines Anbieters.".into());
    }
    let save = move || {
        let (name, content) = read::attachment(&opened.raw, index).ok_or("Diesen Anhang gibt es nicht.")?;
        let folder = crate::dock::shelf::downloads_folder().ok_or("Windows sagt nicht, wo dein Download-Ordner ist.")?;
        keep(&folder, &name, &content).map_err(|_| "Der Anhang ließ sich nicht speichern. Ist noch Platz frei?".to_string())
    };
    let path = tauri::async_runtime::spawn_blocking(save).await.map_err(|e| e.to_string())??;
    let saved = Saved { id: storage::new_id("file"), name: path.file_name().unwrap_or_default().to_string_lossy().into_owned() };
    lock(&state(&app).saved).insert(saved.id.clone(), path);
    Ok(saved)
}

#[tauri::command]
pub async fn mail_attachment_show<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_main(&window)?;
    let path = lock(&state(&app).saved).get(&id).cloned().ok_or("Diese Datei kennt NOVA nicht mehr.")?;
    tauri::async_runtime::spawn_blocking(move || crate::shell::reveal_path(&path)).await.map_err(|e| e.to_string())?.map_err(|_| "Die Datei liegt nicht mehr dort.".into())
}

/// Writes a new file and never over an old one. It carries Windows' mark for files from the
/// internet, so Windows warns before something in it runs.
fn keep(folder: &Path, name: &str, content: &[u8]) -> std::io::Result<PathBuf> {
    let name = file_name(name);
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, format!(".{ending}")),
        _ => (name.as_str(), String::new()),
    };
    for number in 1..1_000 {
        let path = folder.join(if number == 1 { name.clone() } else { format!("{stem} ({number}){ending}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(content)?;
                drop(file);
                #[cfg(windows)]
                let _ = std::fs::write(format!("{}:Zone.Identifier", path.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// A name Windows takes, and only a name: no folders, no second data stream, no device.
fn file_name(given: &str) -> String {
    let safe: String = one_line(given).chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c }).collect();
    let safe = safe.trim_matches(['.', ' ']);
    let mut short: String = safe.chars().take(120).collect();
    if let (true, Some((_, ending))) = (short.len() < safe.len(), safe.rsplit_once('.').filter(|(_, e)| e.chars().count() <= 10)) {
        short = format!("{}.{ending}", short.chars().take(100).collect::<String>().trim_end_matches(['.', ' ']));
    }
    let device = short.split('.').next().unwrap_or_default().trim().to_uppercase();
    let is_device = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (device.len() == 4 && (device.starts_with("COM") || device.starts_with("LPT")) && device.ends_with(|c: char| c.is_ascii_digit()));
    let name = match short.is_empty() {
        true => "Anhang".into(),
        false if is_device => format!("_{short}"),
        false => short,
    };
    // SECURITY: Explorer fetches the picture of these as soon as it shows the folder, from
    // wherever the file says, and signs in there with the Windows account. As text they rest.
    const CALLS_OUT: &[&str] = &["scf", "url", "lnk", "library-ms", "searchconnector-ms", "search-ms", "website", "ini"];
    match name.rsplit_once('.') {
        Some((_, ending)) if CALLS_OUT.contains(&ending.trim().to_lowercase().as_str()) => format!("{name}.txt"),
        _ => name,
    }
}

/// Follows a link of a mail, by its place in it: what opens is what the page showed.
#[tauri::command]
pub async fn mail_open_link<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, index: usize) -> CommandResult<()> {
    only_main(&window)?;
    let opened = whole(&app, &id, || true).await?;
    let link = opened.mail.body.links.get(index).ok_or("Diesen Link gibt es nicht.")?;
    if link.url.starts_with("mailto:") {
        return Err("Das ist eine Mail-Adresse.".into());
    }
    open_in_browser(link.url.clone()).await
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct AnswersView {
    who: String,
    date: i64,
    text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DraftView {
    pub id: String,
    account: String,
    to: String,
    cc: String,
    bcc: String,
    subject: String,
    text: String,
    quote: bool,
    answers: Option<AnswersView>,
    changed: i64,
    state: State,
    problem: Option<String>,
}

impl From<Draft> for DraftView {
    fn from(draft: Draft) -> Self {
        let answers = draft.answers.map(|a| AnswersView { who: a.who, date: a.date, text: a.text });
        Self { id: draft.id, account: draft.account, to: draft.to, cc: draft.cc, bcc: draft.bcc, subject: draft.subject, text: draft.text, quote: draft.quote, answers, changed: draft.changed, state: draft.state, problem: draft.problem }
    }
}

#[tauri::command]
pub async fn mail_drafts<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Vec<DraftView>> {
    only_main(&window)?;
    Ok(compose::all(&app.state::<Database>()).into_iter().map(DraftView::from).collect())
}

/// Keeps what the user typed. Without an id it is a new draft, which starts with the
/// mailbox's signature.
#[tauri::command]
pub async fn mail_draft_save<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, mut draft: Edit) -> CommandResult<DraftView> {
    only_main(&window)?;
    let account = account_of(&app, &draft.account)?;
    if draft.id.is_none() {
        draft.text = compose::with_signature(&draft.text, &account);
    }
    let db = app.state::<Database>();
    let mut saved = compose::edit(&db, draft)?;
    // Now there are the user's own words in it: the assistant leaves it alone.
    if saved.by_nova {
        saved.by_nova = false;
        compose::store(&db, &saved)?;
    }
    Ok(saved.into())
}

/// The user stopped writing for now: a copy goes to the mailbox's drafts folder. Whether that
/// works changes nothing about the draft here.
#[tauri::command]
pub async fn mail_draft_close<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_main(&window)?;
    let draft = compose::load(&app.state::<Database>(), &id).ok_or("Diesen Entwurf gibt es nicht mehr.")?;
    if draft.state == State::Draft {
        super::keep_copy(&app, draft).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn mail_draft_delete<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<()> {
    only_main(&window)?;
    let db = app.state::<Database>();
    let Some(draft) = compose::load(&db, &id) else { return Ok(()) };
    if draft.state != State::Draft {
        return Err("Diese Mail ist schon unterwegs.".into());
    }
    compose::remove(&db, &id)?;
    if let Ok(account) = account_of(&app, &draft.account) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { super::drop_copy(&app, &account, &draft).await });
    }
    Ok(())
}

/// Starts an answer: to the sender, or to everyone who got the mail.
#[tauri::command]
pub async fn mail_reply<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String, everyone: bool) -> CommandResult<DraftView> {
    only_main(&window)?;
    let opened = whole(&app, &id, || true).await?;
    let draft = compose::reply(&opened.account, &opened.mail, Some(opened.known.spot), everyone, "");
    compose::store(&app.state::<Database>(), &draft)?;
    Ok(draft.into())
}

/// Shows exactly what would be sent. The ticket in the answer is the only way to send it.
#[tauri::command]
pub async fn mail_send_preview<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: String) -> CommandResult<Preview> {
    only_main(&window)?;
    let draft = compose::load(&app.state::<Database>(), &id).ok_or("Diesen Entwurf gibt es nicht mehr.")?;
    let account = account_of(&app, &draft.account)?;
    state(&app).outbox.preview(&account, &draft)
}

/// The user said yes to the preview: ten seconds later it goes.
#[tauri::command]
pub async fn mail_send<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, ticket: String) -> CommandResult<Going> {
    only_main(&window)?;
    super::send(&app, &ticket)
}

#[tauri::command]
pub async fn mail_send_undo<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, draft: String) -> CommandResult<bool> {
    only_main(&window)?;
    Ok(state(&app).outbox.undo(&draft))
}

/// What is on its way out, or how the last ones ended. `seen` forgets one that is done.
#[tauri::command]
pub async fn mail_outbox<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, seen: Option<String>) -> CommandResult<Vec<Going>> {
    only_main(&window)?;
    let mail = state(&app);
    if let Some(draft) = seen {
        mail.outbox.clear(&draft);
    }
    Ok(mail.outbox.going())
}

// ---------------------------------------------------------------------------
// The dock's widget
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize)]
pub struct Widget {
    /// No mailbox yet: the widget offers to set one up.
    ready: bool,
    unread: u32,
    rows: Vec<Row>,
    troubles: Vec<Trouble>,
}

/// The newest mails of all inboxes for the dock. Asked at most once a minute, and not at all
/// while a game fills the screen.
#[tauri::command]
pub async fn mail_widget<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Widget> {
    crate::dock::only_dock(&window)?;
    if super::accounts(&app).is_empty() {
        return Ok(Widget::default());
    }
    let last = lock(&state(&app).widget).clone();
    if let Some((asked, widget)) = last {
        if asked.elapsed() < Duration::from_secs(60) || crate::assistant::fullscreen_in_front() {
            return Ok(widget);
        }
    }
    let listing = list(&app, None, Place::Inbox, Filter::All, &HashMap::new(), 8).await?;
    let mut rows = listing.rows;
    // The unread ones are why one looks; read ones fill up.
    rows.sort_by_key(|row| (!row.unread, std::cmp::Reverse(row.date)));
    rows.truncate(3);
    let widget = Widget { ready: true, unread: listing.unread, rows, troubles: listing.troubles };
    *lock(&state(&app).widget) = Some((std::time::Instant::now(), widget.clone()));
    Ok(widget)
}

/// Opens the Mail page, at a mail if one was clicked.
#[tauri::command]
pub async fn mail_show<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, id: Option<String>) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let id = id.filter(|id| state(&app).known(id).is_ok());
    show(&app, id);
    Ok(())
}

pub(super) fn show<R: Runtime>(app: &AppHandle<R>, id: Option<String>) {
    *lock(&state(app).to_show) = id;
    crate::desktop::open_main_at(app, "mail", "");
    let _ = tauri::Emitter::emit_to(app, crate::desktop::MAIN_LABEL, "mail://show", ());
}

/// The page takes the mail it should open, once.
#[tauri::command]
pub async fn mail_show_take<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) -> CommandResult<Option<String>> {
    only_main(&window)?;
    Ok(lock(&state(&app).to_show).take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_name_is_only_a_name() {
        for (given, kept) in [
            ("Rechnung März.pdf", "Rechnung März.pdf"),
            ("..\\..\\Startup\\x.exe", "_.._Startup_x.exe"),
            ("C:\\Windows\\a.dll", "C__Windows_a.dll"),
            ("a.txt:versteckt.exe", "a.txt_versteckt.exe"),
            ("foto\u{202E}gpj.exe", "fotogpj.exe"),
            ("x.pdf . . ", "x.pdf"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("...", "Anhang"),
            ("", "Anhang"),
        ] {
            assert_eq!(file_name(given), kept, "{given:?}");
        }
        // What Explorer would follow by itself stays a text.
        for calls_out in ["Rechnung.scf", "Rechnung.URL", "Bilder.library-ms", "a.lnk "] {
            assert!(file_name(calls_out).ends_with(".txt"), "{calls_out:?}");
        }
        let long = file_name(&format!("{}.pdf", "ä".repeat(400)));
        assert!(long.ends_with(".pdf") && long.chars().count() == 104, "{long}");
    }

    #[test]
    fn saving_never_overwrites_and_marks_the_file() {
        let folder = std::env::temp_dir().join(format!("nova-mail-{}", storage::new_id("t")));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.b.pdf"), "meins").unwrap();
        let first = keep(&folder, "a.b.pdf", b"eins").unwrap();
        let second = keep(&folder, "a.b.pdf", b"zwei").unwrap();
        assert_eq!((first.file_name().unwrap().to_str(), second.file_name().unwrap().to_str()), (Some("a.b (2).pdf"), Some("a.b (3).pdf")));
        assert_eq!(std::fs::read(folder.join("a.b.pdf")).unwrap(), b"meins");
        #[cfg(windows)]
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", first.display())).unwrap().contains("ZoneId=3"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn finds_a_bridge_by_its_greeting() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for hello in ["* OK Proton Mail Bridge", "HTTP/1.1 400"] {
                let _ = listener.accept().unwrap().0.write_all(hello.as_bytes());
            }
        });
        assert!(greets(port, b"* OK"));
        assert!(!greets(port, b"* OK"), "something else on that port");
        assert!(!greets(1, b"* OK"));
    }
}
