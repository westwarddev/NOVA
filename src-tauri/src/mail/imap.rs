//! Reading a mailbox. One connection per account, kept for a few minutes and replaced when
//! it broke; everything asked of it has a time limit. Nothing here marks a mail as read by
//! looking at it (`BODY.PEEK`), and nothing is ever deleted for good.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_imap::error::Error as ImapError;
use async_imap::imap_proto::{AttributeValue, MailboxDatum, NameAttribute, Response, Status};
use async_imap::{Client, Session};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

use super::account::{Account, Security};
use super::net::{self, Fault, Stream};
use super::read::{self, Head};

/// How much of each mail the list needs: its headers and the first lines.
const HEAD_BYTES: usize = 24 * 1024;
/// A mail bigger than this is shown from its beginning, without what hangs on it.
const MOST_BYTES: u32 = 40 * 1024 * 1024;
const BEGINNING: u32 = 2 * 1024 * 1024;
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(60);
const CLOSE_AFTER: Duration = Duration::from_secs(5 * 60);
pub const QUICK: Duration = Duration::from_secs(30);
pub const LONG: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Inbox,
    Archive,
    Sent,
    Trash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    #[default]
    All,
    Unread,
    Starred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Seen,
    Starred,
    Answered,
}

impl Mark {
    fn flag(self) -> &'static str {
        match self {
            Mark::Seen => "\\Seen",
            Mark::Starred => "\\Flagged",
            Mark::Answered => "\\Answered",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags {
    pub seen: bool,
    pub starred: bool,
    pub answered: bool,
    deleted: bool,
}

/// One answer to a FETCH, as far as it was asked for.
#[derive(Default)]
struct Row {
    uid: u32,
    flags: Flags,
    size: Option<u32>,
    date: Option<i64>,
    raw: Option<Vec<u8>>,
}

fn row(values: &[AttributeValue]) -> Row {
    let mut row = Row::default();
    for value in values {
        match value {
            AttributeValue::Uid(uid) => row.uid = *uid,
            AttributeValue::Rfc822Size(size) => row.size = Some(*size),
            AttributeValue::InternalDate(date) => row.date = internal_date(date),
            AttributeValue::BodySection { data, .. } => row.raw = Some(data.as_deref().unwrap_or_default().to_vec()),
            AttributeValue::Flags(flags) => {
                for flag in flags {
                    match flag.to_ascii_lowercase().as_str() {
                        "\\seen" => row.flags.seen = true,
                        "\\flagged" => row.flags.starred = true,
                        "\\answered" => row.flags.answered = true,
                        "\\deleted" => row.flags.deleted = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    row
}

/// " 1-Dec-2026 10:04:00 +0100", in milliseconds.
fn internal_date(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let mut parts = text.split([' ', '-', ':']).filter(|part| !part.is_empty());
    let day = parts.next()?.parse().ok()?;
    let month = parts.next()?.to_ascii_lowercase();
    let month = MONTHS.iter().position(|known| *known == month)? as u8 + 1;
    let mut number = || parts.next()?.parse::<u16>().ok();
    let (year, hour, minute, second) = (number()?, number()? as u8, number()? as u8, number()? as u8);
    let zone = text.rsplit(' ').next().filter(|zone| zone.len() == 5 && zone.is_ascii()).unwrap_or("+0000");
    let date = mail_parser::DateTime { year, month, day, hour, minute, second, tz_before_gmt: zone.starts_with('-'), tz_hour: zone[1..3].parse().ok()?, tz_minute: zone[3..].parse().ok()? };
    Some(date.to_timestamp() * 1000)
}

/// Where one mail lies. `validity` changes when the server renumbered the folder; an old
/// number would then mean another mail.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Spot {
    pub folder: String,
    pub validity: u32,
    pub uid: u32,
}

#[derive(Debug, Clone)]
pub struct Found {
    pub spot: Spot,
    pub head: Arc<Head>,
    pub flags: Flags,
}

#[derive(Debug, Default)]
pub struct Page {
    pub found: Vec<Found>,
    /// Where the next page starts, if there is one.
    pub next: Option<u32>,
    pub unread: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Folders {
    archive: Option<String>,
    all: Option<String>,
    sent: Option<String>,
    drafts: Option<String>,
    trash: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Can {
    moves: bool,
    uidplus: bool,
    gmail: bool,
}

pub struct Live {
    session: Session<Stream>,
    can: Can,
    folders: Folders,
    /// The open folder: name, its number series, how many mails are in it.
    open: Option<(String, u32, u32)>,
    used: Instant,
    /// The Bridge's certificate as seen, for the first time.
    pub seen_pin: Option<String>,
}

/// SECURITY: the crate's errors can hold pieces of mails or commands; only their kind leaves.
fn fault(error: ImapError) -> Fault {
    match error {
        ImapError::No(_) | ImapError::Bad(_) | ImapError::Validate(_) | ImapError::Append => Fault::Refused,
        _ => Fault::Lost,
    }
}

/// Sends one command and hands over every answer until the server says how it went. The
/// crate's own lists can't tell "that was all" from "the connection broke off", and a broken
/// connection must not look like an empty inbox. `lines` after the first are literals with
/// what follows them, sent when the server asks for them.
async fn ask(session: &mut Session<Stream>, lines: Vec<String>, mut each: impl FnMut(&Response<'_>)) -> Result<(), Fault> {
    let mut lines = lines.into_iter();
    let id = session.run_command(lines.next().unwrap_or_default()).await.map_err(fault)?;
    loop {
        let response = session.read_response().await.map_err(|_| Fault::Lost)?.ok_or(Fault::Lost)?;
        match response.parsed() {
            Response::Continue { .. } => session.run_command_untagged(lines.next().ok_or(Fault::Lost)?).await.map_err(fault)?,
            Response::Done { tag, status, .. } if *tag == id => return if *status == Status::Ok { Ok(()) } else { Err(Fault::Refused) },
            other => each(other),
        }
    }
}

async fn fetch(session: &mut Session<Stream>, command: String) -> Result<Vec<Row>, Fault> {
    let mut rows = Vec::new();
    ask(session, vec![command], |response| {
        if let Response::Fetch(_, values) = response {
            rows.push(row(values));
        }
    })
    .await?;
    // A server may mention other mails in between; those come without a number.
    rows.retain(|row| row.uid != 0);
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Connecting
// ---------------------------------------------------------------------------

pub async fn connect(account: &Account, password: &str) -> Result<Live, Fault> {
    let server = &account.imap;
    let trust = account.trust(server, &account.imap_pin);
    let stream = net::reach(server).await?;
    let (client, seen_pin) = match server.security {
        Security::Tls => {
            let (stream, pin) = net::encrypt(stream, &server.host, &trust).await?;
            let mut client = Client::new(stream);
            greeting(&mut client).await?;
            (client, pin)
        }
        Security::Starttls => {
            let mut client = Client::new(stream);
            greeting(&mut client).await?;
            match timeout(QUICK, client.run_command_and_check_ok("STARTTLS", None)).await {
                Ok(Ok(())) => {}
                Ok(Err(ImapError::No(_) | ImapError::Bad(_))) => return Err(Fault::NoEncryption),
                Ok(Err(_)) => return Err(Fault::Lost),
                Err(_) => return Err(Fault::Timeout),
            }
            // Whatever came in the clear after the answer is thrown away with the old client.
            let (stream, pin) = net::encrypt(client.into_inner(), &server.host, &trust).await?;
            (Client::new(stream), pin)
        }
        #[cfg(test)]
        Security::Plain => {
            let mut client = Client::new(stream);
            greeting(&mut client).await?;
            (client, None)
        }
    };
    let login = timeout(QUICK, client.login(&account.user, password)).await.map_err(|_| Fault::Timeout)?;
    let mut session = login.map_err(|(error, _)| match error {
        ImapError::No(_) | ImapError::Bad(_) | ImapError::Validate(_) => Fault::Login,
        _ => Fault::Lost,
    })?;
    let can = timeout(QUICK, session.capabilities()).await.map_err(|_| Fault::Timeout)?.map_err(fault)?;
    let can = Can { moves: can.has_str("MOVE"), uidplus: can.has_str("UIDPLUS"), gmail: can.has_str("X-GM-EXT-1") };
    let folders = timeout(QUICK, folders(&mut session)).await.map_err(|_| Fault::Timeout)??;
    Ok(Live { session, can, folders, open: None, used: Instant::now(), seen_pin })
}

async fn greeting(client: &mut Client<Stream>) -> Result<(), Fault> {
    match timeout(QUICK, client.read_response()).await {
        Ok(Ok(Some(_))) => Ok(()),
        Ok(_) => Err(Fault::Lost),
        Err(_) => Err(Fault::Timeout),
    }
}

async fn folders(session: &mut Session<Stream>) -> Result<Folders, Fault> {
    let mut names: Vec<(String, Option<String>, Vec<NameAttribute<'static>>)> = Vec::new();
    ask(session, vec!["LIST \"\" \"*\"".into()], |response| {
        if let Response::MailboxData(MailboxDatum::List(list)) = response {
            let attributes = list.name_attributes.iter().map(|a| a.clone().into_owned()).collect();
            names.push((list.name.to_string(), list.delimiter.as_ref().map(|d| d.to_string()), attributes));
        }
    })
    .await?;
    let mut found = Folders::default();
    let mut by_name = Folders::default();
    for (real, delimiter, attributes) in names {
        if attributes.iter().any(|a| matches!(a, NameAttribute::NoSelect)) {
            continue;
        }
        for attribute in &attributes {
            let slot = match attribute {
                NameAttribute::Archive => &mut found.archive,
                NameAttribute::All => &mut found.all,
                NameAttribute::Sent => &mut found.sent,
                NameAttribute::Drafts => &mut found.drafts,
                NameAttribute::Trash => &mut found.trash,
                _ => continue,
            };
            slot.get_or_insert_with(|| real.clone());
        }
        // Servers that don't say what a folder is for: by the names the usual programs give.
        let readable = from_mutf7(&real).to_lowercase();
        let last = match delimiter.as_deref() {
            Some(between) if !between.is_empty() => readable.rsplit(between).next().unwrap_or(&readable).to_string(),
            _ => readable.clone(),
        };
        let slot = match last.as_str() {
            "archive" | "archiv" | "archives" => &mut by_name.archive,
            "all mail" | "alle nachrichten" => &mut by_name.all,
            "sent" | "sent items" | "sent messages" | "sent mail" | "gesendet" | "gesendete elemente" | "gesendete objekte" => &mut by_name.sent,
            "drafts" | "draft" | "entwürfe" | "entwurf" => &mut by_name.drafts,
            "trash" | "bin" | "deleted" | "deleted items" | "deleted messages" | "papierkorb" | "gelöscht" | "gelöschte elemente" | "gelöschte objekte" => &mut by_name.trash,
            _ => continue,
        };
        slot.get_or_insert(real);
    }
    Ok(Folders {
        archive: found.archive.or(by_name.archive),
        all: found.all.or(by_name.all),
        sent: found.sent.or(by_name.sent),
        drafts: found.drafts.or(by_name.drafts),
        trash: found.trash.or(by_name.trash),
    })
}

/// IMAP's own way to write umlauts in folder names: "Entw&APw-rfe".
fn from_mutf7(name: &str) -> String {
    use base64::Engine;
    let mut out = String::new();
    let mut rest = name;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('-') else {
            out.push_str(&rest[at..]);
            return out;
        };
        let code = &rest[at + 1..at + end];
        if code.is_empty() {
            out.push('&');
        } else {
            let bytes = base64::engine::general_purpose::STANDARD_NO_PAD.decode(code.replace(',', "/")).unwrap_or_default();
            let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
            out.push_str(&String::from_utf16_lossy(&units));
        }
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// What can be asked
// ---------------------------------------------------------------------------

impl Live {
    pub fn folder(&self, place: Place) -> Result<String, Fault> {
        let missing = |what: &str| Fault::Other(format!("In diesem Postfach gibt es {what}."));
        match place {
            Place::Inbox => Ok("INBOX".into()),
            // At Gmail, archiving means: out of the inbox, and still among all mails.
            Place::Archive => self.folders.archive.clone().or_else(|| self.folders.all.clone()).ok_or_else(|| missing("keinen Archiv-Ordner")),
            Place::Sent => self.folders.sent.clone().ok_or_else(|| missing("keinen Ordner für Gesendetes")),
            Place::Trash => self.folders.trash.clone().ok_or_else(|| missing("keinen Papierkorb")),
        }
    }

    pub fn drafts(&self) -> Option<String> {
        self.folders.drafts.clone()
    }

    /// Opens a folder; `again` also when it is open already, to learn what came in.
    async fn open(&mut self, folder: &str, again: bool) -> Result<(u32, u32), Fault> {
        if let Some((name, validity, exists)) = &self.open {
            if name == folder && !again {
                return Ok((*validity, *exists));
            }
        }
        self.open = None;
        let mailbox = self.session.select(folder).await.map_err(fault)?;
        let validity = mailbox.uid_validity.unwrap_or(0);
        self.open = Some((folder.to_string(), validity, mailbox.exists));
        Ok((validity, mailbox.exists))
    }

    /// Opens the folder a mail lies in and makes sure its number still means that mail.
    async fn open_spot(&mut self, spot: &Spot) -> Result<(), Fault> {
        let (validity, _) = self.open(&spot.folder, false).await?;
        if validity == spot.validity {
            Ok(())
        } else {
            Err(Fault::Gone)
        }
    }

    /// Asks for mails by what is in them. Words go as they are: quoted when they are plain
    /// ASCII, otherwise as literals, so nothing in them can become part of the command.
    async fn search(&mut self, start: &str, words: &[(&str, &str)]) -> Result<Vec<u32>, Fault> {
        let mut lines = vec![String::from("UID SEARCH")];
        if words.iter().any(|(_, word)| !word.is_ascii()) {
            lines[0].push_str(" CHARSET UTF-8");
        }
        if !start.is_empty() {
            lines[0].push_str(&format!(" {start}"));
        }
        for (key, word) in words {
            let word: String = word.chars().filter(|c| !c.is_control()).collect();
            let last = lines.last_mut().expect("there is always a first line");
            if word.is_ascii() {
                last.push_str(&format!(" {key} \"{}\"", word.replace('\\', "\\\\").replace('"', "\\\"")));
            } else {
                last.push_str(&format!(" {key} {{{}}}", word.len()));
                lines.push(word);
            }
        }
        let mut found = Vec::new();
        ask(&mut self.session, lines, |response| {
            if let Response::MailboxData(MailboxDatum::Search(uids)) = response {
                found.extend(uids.iter().copied());
            }
        })
        .await?;
        // The highest number came in last.
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.dedup();
        Ok(found)
    }

    pub async fn page(&mut self, cache: &Cache, place: Place, filter: Filter, skip: u32, most: u32) -> Result<Page, Fault> {
        let folder = self.folder(place)?;
        let (validity, exists) = self.open(&folder, true).await?;
        if exists == 0 {
            return Ok(Page { unread: Some(0), ..Page::default() });
        }
        let unread = self.search("UNSEEN UNDELETED", &[]).await?;
        let (listed, next) = match filter {
            Filter::All => {
                let last = exists.saturating_sub(skip);
                if last == 0 {
                    return Ok(Page { unread: Some(unread.len() as u32), ..Page::default() });
                }
                let first = last.saturating_sub(most - 1).max(1);
                let listed = fetch(&mut self.session, format!("FETCH {first}:{last} (UID FLAGS)")).await?;
                (listed, (first > 1).then_some(skip + most))
            }
            Filter::Unread | Filter::Starred => {
                let uids = if filter == Filter::Unread { unread.clone() } else { self.search("FLAGGED UNDELETED", &[]).await? };
                let here: Vec<u32> = uids.iter().skip(skip as usize).take(most as usize).copied().collect();
                let more = uids.len() as u32 > skip + most;
                (self.flags_of(&here).await?, more.then_some(skip + most))
            }
        };
        let found = self.heads(cache, &folder, validity, listed).await?;
        Ok(Page { found, next, unread: Some(unread.len() as u32) })
    }

    /// Looks through the mailbox. Gmail searches like on its own page ("from:max rechnung");
    /// everywhere else each word has to be somewhere in the mail.
    pub async fn look_for(&mut self, cache: &Cache, query: &str, most: usize) -> Result<Vec<Found>, Fault> {
        let query: String = query.chars().take(200).collect();
        let words: Vec<(&str, &str)> = if self.can.gmail { vec![("X-GM-RAW", query.trim())] } else { query.split_whitespace().take(8).map(|w| ("TEXT", w)).collect() };
        if words.iter().all(|(_, word)| word.is_empty()) {
            return Ok(Vec::new());
        }
        let folders: Vec<String> = match (&self.folders.all, self.can.gmail) {
            (Some(all), true) => vec![all.clone()],
            _ => [Some("INBOX".to_string()), self.folders.archive.clone(), self.folders.sent.clone()].into_iter().flatten().collect(),
        };
        let mut all = Vec::new();
        for folder in folders {
            let (validity, exists) = self.open(&folder, true).await?;
            if exists == 0 {
                continue;
            }
            let mut uids = self.search("UNDELETED", &words).await?;
            uids.truncate(most);
            let listed = self.flags_of(&uids).await?;
            all.extend(self.heads(cache, &folder, validity, listed).await?);
        }
        all.sort_by_key(|found| std::cmp::Reverse(found.head.date));
        all.truncate(most);
        Ok(all)
    }

    async fn flags_of(&mut self, uids: &[u32]) -> Result<Vec<Row>, Fault> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        fetch(&mut self.session, format!("UID FETCH {} (UID FLAGS)", set(uids))).await
    }

    /// The mails' senders, subjects and first lines; only what isn't known yet is fetched.
    async fn heads(&mut self, cache: &Cache, folder: &str, validity: u32, listed: Vec<Row>) -> Result<Vec<Found>, Fault> {
        let mut rows: Vec<(u32, Flags)> = listed.into_iter().map(|row| (row.uid, row.flags)).filter(|(_, flags)| !flags.deleted).collect();
        rows.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
        rows.dedup_by_key(|row| row.0);
        let spot = |uid: u32| Spot { folder: folder.to_string(), validity, uid };
        let missing: Vec<u32> = rows.iter().map(|(uid, _)| *uid).filter(|uid| cache.head(&spot(*uid)).is_none()).collect();
        if !missing.is_empty() {
            let command = format!("UID FETCH {} (UID INTERNALDATE RFC822.SIZE BODY.PEEK[]<0.{HEAD_BYTES}>)", set(&missing));
            for row in fetch(&mut self.session, command).await? {
                let Some(raw) = row.raw else { continue };
                cache.keep_head(spot(row.uid), Arc::new(read::head(&raw, row.size.unwrap_or(raw.len() as u32), row.date)));
            }
        }
        Ok(rows.into_iter().filter_map(|(uid, flags)| Some(Found { head: cache.head(&spot(uid))?, spot: spot(uid), flags })).collect())
    }

    /// A whole mail, and whether only its beginning was fetched.
    pub async fn raw(&mut self, cache: &Cache, spot: &Spot) -> Result<(Arc<Vec<u8>>, Flags, bool), Fault> {
        self.open_spot(spot).await?;
        let listed = fetch(&mut self.session, format!("UID FETCH {} (UID FLAGS RFC822.SIZE)", spot.uid)).await?;
        let known = listed.iter().find(|row| row.uid == spot.uid).ok_or(Fault::Gone)?;
        let (now, big) = (known.flags, known.size.unwrap_or(0) > MOST_BYTES);
        if now.deleted {
            return Err(Fault::Gone);
        }
        if let Some(raw) = cache.raw(spot) {
            return Ok((raw, now, big));
        }
        let part = if big { format!("<0.{BEGINNING}>") } else { String::new() };
        let fetched = fetch(&mut self.session, format!("UID FETCH {} (UID BODY.PEEK[]{part})", spot.uid)).await?;
        let raw = Arc::new(fetched.into_iter().filter(|row| row.uid == spot.uid).find_map(|row| row.raw).ok_or(Fault::Gone)?);
        cache.keep_raw(spot.clone(), raw.clone());
        Ok((raw, now, big))
    }

    pub async fn mark(&mut self, spot: &Spot, mark: Mark, on: bool) -> Result<(), Fault> {
        self.open_spot(spot).await?;
        let command = format!("UID STORE {} {}FLAGS.SILENT ({})", spot.uid, if on { '+' } else { '-' }, mark.flag());
        ask(&mut self.session, vec![command], |_| {}).await
    }

    /// Moves a mail. Without the server's own "move" it is copied, and only the old copy
    /// marked as deleted: never a general clean-up, which would also hit other mails.
    pub async fn move_to(&mut self, spot: &Spot, target: &str) -> Result<(), Fault> {
        self.open_spot(spot).await?;
        if spot.folder == target {
            return Ok(());
        }
        let uid = spot.uid.to_string();
        if self.can.moves {
            self.session.uid_mv(&uid, target).await.map_err(fault)?;
        } else {
            self.session.uid_copy(&uid, target).await.map_err(fault)?;
            ask(&mut self.session, vec![format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)")], |_| {}).await?;
            if self.can.uidplus {
                ask(&mut self.session, vec![format!("UID EXPUNGE {uid}")], |_| {}).await?;
            }
        }
        // The counts changed; the next look asks again.
        self.open = None;
        Ok(())
    }

    /// Where mails with this Message-ID lie in a folder, newest first.
    pub async fn with_message_id(&mut self, folder: &str, message_id: &str) -> Result<Vec<Spot>, Fault> {
        let (validity, exists) = self.open(folder, true).await?;
        if exists == 0 || message_id.is_empty() {
            return Ok(Vec::new());
        }
        let uids = self.search("UNDELETED", &[("HEADER Message-ID", message_id)]).await?;
        Ok(uids.into_iter().map(|uid| Spot { folder: folder.into(), validity, uid }).collect())
    }

    pub async fn append(&mut self, folder: &str, flags: &str, raw: &[u8]) -> Result<(), Fault> {
        self.session.append(folder, Some(flags), None, raw).await.map_err(fault)?;
        self.open = None;
        Ok(())
    }
}

fn set(uids: &[u32]) -> String {
    uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

// ---------------------------------------------------------------------------
// The connection that is kept, and what is remembered (in memory only)
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct Cache {
    heads: Mutex<HashMap<Spot, Arc<Head>>>,
    raws: Mutex<VecDeque<(Spot, Arc<Vec<u8>>)>>,
}

impl Cache {
    const HEADS: usize = 3_000;
    const RAWS: usize = 8;
    const RAW_BYTES: usize = 48 * 1024 * 1024;

    fn head(&self, spot: &Spot) -> Option<Arc<Head>> {
        self.heads.lock().ok()?.get(spot).cloned()
    }

    fn keep_head(&self, spot: Spot, head: Arc<Head>) {
        if let Ok(mut heads) = self.heads.lock() {
            if heads.len() >= Self::HEADS {
                heads.clear();
            }
            heads.insert(spot, head);
        }
    }

    fn raw(&self, spot: &Spot) -> Option<Arc<Vec<u8>>> {
        self.raws.lock().ok()?.iter().find(|(known, _)| known == spot).map(|(_, raw)| raw.clone())
    }

    fn keep_raw(&self, spot: Spot, raw: Arc<Vec<u8>>) {
        if let Ok(mut raws) = self.raws.lock() {
            raws.push_front((spot, raw));
            while raws.len() > Self::RAWS || (raws.len() > 1 && raws.iter().map(|(_, raw)| raw.len()).sum::<usize>() > Self::RAW_BYTES) {
                raws.pop_back();
            }
        }
    }
}

type Password = Box<dyn Fn() -> Option<String> + Send + Sync>;

pub struct Mailbox {
    live: tokio::sync::Mutex<Option<Live>>,
    password: Password,
    pub cache: Cache,
    /// The last password was refused: nothing tries again on its own, or the provider might
    /// lock the account.
    pub refused: AtomicBool,
}

pub struct Lease<'a> {
    place: tokio::sync::MutexGuard<'a, Option<Live>>,
    live: Option<Live>,
    kept: bool,
}

impl Mailbox {
    pub fn password(&self) -> Option<String> {
        (self.password)()
    }

    pub fn new(password: Password) -> Self {
        Self { live: tokio::sync::Mutex::new(None), password, cache: Cache::default(), refused: AtomicBool::new(false) }
    }

    /// The connection, for one job. It is taken out while the job runs: if that is given up
    /// halfway, the connection goes with it, because nobody knows what it would say next.
    pub async fn lease(&self, account: &Account) -> Result<Lease<'_>, Fault> {
        let mut place = self.live.lock().await;
        if let Some(mut live) = place.take() {
            let awake = live.used.elapsed() < ASK_AGAIN_AFTER || matches!(timeout(Duration::from_secs(8), live.session.noop()).await, Ok(Ok(())));
            if awake {
                return Ok(Lease { place, live: Some(live), kept: true });
            }
        }
        let password = (self.password)().ok_or(Fault::Login)?;
        match connect(account, &password).await {
            Ok(live) => {
                self.refused.store(false, Ordering::Relaxed);
                Ok(Lease { place, live: Some(live), kept: false })
            }
            Err(error) => {
                if error == Fault::Login {
                    self.refused.store(true, Ordering::Relaxed);
                }
                Err(error)
            }
        }
    }

    /// Hangs up when the connection wasn't needed for a while.
    pub fn rest(&self) {
        if let Ok(mut place) = self.live.try_lock() {
            if place.as_ref().is_some_and(|live| live.used.elapsed() > CLOSE_AFTER) {
                *place = None;
            }
        }
    }
}

impl Lease<'_> {
    pub fn live(&mut self) -> &mut Live {
        self.live.as_mut().expect("a lease always has its connection until it is done")
    }

    /// Puts the connection back if it is still good. True: it had gone stale since the last
    /// job, so the same job is worth another try on a new one.
    pub fn done<T>(mut self, result: &Result<T, Fault>) -> bool {
        match result {
            Ok(_) | Err(Fault::Refused | Fault::Gone | Fault::Other(_) | Fault::Superseded) => {
                if let Some(mut live) = self.live.take() {
                    live.used = Instant::now();
                    *self.place = Some(live);
                }
                false
            }
            Err(Fault::Lost) => self.kept,
            Err(_) => false,
        }
    }
}

/// Runs a job on the account's connection, with a time limit. A connection that died while
/// nobody looked is replaced once.
macro_rules! on_server {
    ($mailbox:expr, $account:expr, $limit:expr, $live:ident => $job:expr) => {
        loop {
            let mut lease = match $mailbox.lease($account).await {
                Ok(lease) => lease,
                Err(error) => break Err(error),
            };
            let result = {
                let $live = lease.live();
                tokio::time::timeout($limit, $job).await.unwrap_or(Err($crate::mail::net::Fault::Timeout))
            };
            if !lease.done(&result) {
                break result;
            }
        }
    };
}
pub(super) use on_server;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_german_folder_names() {
        assert_eq!(from_mutf7("Entw&APw-rfe"), "Entwürfe");
        assert_eq!(from_mutf7("[Gmail]/Alle Nachrichten"), "[Gmail]/Alle Nachrichten");
        assert_eq!(from_mutf7("Gel&APY-schte Objekte"), "Gelöschte Objekte");
        assert_eq!(from_mutf7("R&-D &kaputt"), "R&D &kaputt");
    }

    #[test]
    fn reads_when_a_mail_came_in() {
        assert_eq!(internal_date(" 1-Dec-2026 10:04:05 +0100"), Some(1_796_115_845_000));
        assert_eq!(internal_date("01-Dec-2026 09:04:05 +0000"), internal_date(" 1-Dec-2026 10:04:05 +0100"));
        assert_eq!(internal_date("01-Foo-2026 09:04:05 +0000"), None);
        assert_eq!(internal_date(""), None);
    }
}
