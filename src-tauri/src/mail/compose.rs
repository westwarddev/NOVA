//! Mails the user is writing: kept on this PC until they are sent, and turned into a real
//! message at the very end.

use lettre::message::header::ContentType;
use lettre::message::Mailbox;
use lettre::Message;
use serde::{Deserialize, Serialize};

use super::account::Account;
use super::html;
use super::imap::Spot;
use super::read::{Opened, Person};
use super::text::{cut, one_line, visible};
use crate::storage::{self, Database};

const INDEX: &str = "nova.mail.drafts";
const MOST_DRAFTS: usize = 100;
const MOST_PEOPLE: usize = 50;
const MOST_TEXT: usize = 60_000;
const MOST_QUOTE: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Draft,
    /// Confirmed, and in its ten seconds before it leaves.
    Waiting,
    /// On its way; no way back any more.
    Sending,
}

/// The mail a draft answers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Answers {
    pub message_id: String,
    pub references: Vec<String>,
    pub who: String,
    pub date: i64,
    /// What it said, to be quoted below the answer.
    pub text: String,
    /// Who was part of it: an address that isn't in here is new to the conversation.
    pub people: Vec<String>,
    pub spot: Option<Spot>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Draft {
    pub id: String,
    pub account: String,
    /// As the user typed them; read when it matters.
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// Put the answered mail's text below.
    pub quote: bool,
    pub answers: Option<Answers>,
    pub changed: i64,
    pub state: State,
    /// Why it didn't go out, in the user's words.
    pub problem: Option<String>,
    /// The assistant made it, so it may change it.
    pub by_nova: bool,
    /// The Message-ID of its copy in the mailbox's own drafts folder.
    pub copy: Option<String>,
}

/// What the page may change about a draft. Whom it answers isn't part of that.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Edit {
    pub id: Option<String>,
    pub account: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    pub quote: bool,
}

// ---------------------------------------------------------------------------
// Keeping them
// ---------------------------------------------------------------------------

fn key(id: &str) -> String {
    format!("nova.mail.draft.{id}")
}

fn index(db: &Database) -> Vec<String> {
    db.with(|c| storage::kv_get(c, INDEX)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

pub fn load(db: &Database, id: &str) -> Option<Draft> {
    if !storage::is_identifier(id, 64) {
        return None;
    }
    db.with(|c| storage::kv_get(c, &key(id))).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok())
}

/// All drafts, the newest first.
pub fn all(db: &Database) -> Vec<Draft> {
    let mut drafts: Vec<Draft> = index(db).iter().filter_map(|id| load(db, id)).collect();
    drafts.sort_by_key(|draft| std::cmp::Reverse(draft.changed));
    drafts
}

pub fn store(db: &Database, draft: &Draft) -> Result<(), String> {
    let mut ids = index(db);
    if !ids.contains(&draft.id) {
        if ids.len() >= MOST_DRAFTS {
            return Err("Du hast sehr viele Entwürfe. Räum erst ein paar davon weg.".into());
        }
        ids.push(draft.id.clone());
    }
    let json = serde_json::to_string(draft).map_err(|e| e.to_string())?;
    let list = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
    db.with(|c| {
        storage::kv_set(c, &key(&draft.id), &json)?;
        storage::kv_set(c, INDEX, &list)
    })
}

pub fn remove(db: &Database, id: &str) -> Result<(), String> {
    let mut ids = index(db);
    ids.retain(|known| known != id);
    let list = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
    db.with(|c| {
        storage::kv_delete(c, &key(id))?;
        storage::kv_set(c, INDEX, &list)
    })
}

/// Takes over what the user typed. A mail that is on its way can't be changed any more.
pub fn edit(db: &Database, edit: Edit) -> Result<Draft, String> {
    let mut draft = match &edit.id {
        Some(id) => load(db, id).ok_or("Diesen Entwurf gibt es nicht mehr.")?,
        None => Draft { id: storage::new_id("mail"), ..Draft::default() },
    };
    if draft.state != State::Draft {
        return Err("Diese Mail ist schon unterwegs.".into());
    }
    if edit.text.chars().count() > MOST_TEXT {
        return Err("Die Mail ist zu lang.".into());
    }
    let line = |text: &str, most: usize| cut(&one_line(text), most);
    draft.account = edit.account;
    draft.to = line(&edit.to, 4_000);
    draft.cc = line(&edit.cc, 4_000);
    draft.bcc = line(&edit.bcc, 4_000);
    draft.subject = line(&edit.subject, 500);
    draft.text = edit.text.replace("\r\n", "\n");
    draft.quote = edit.quote && draft.answers.is_some();
    draft.problem = None;
    draft.changed = storage::now_millis();
    store(db, &draft)?;
    Ok(draft)
}

/// After a start: a mail whose ten seconds were cut short stayed here, one that was just
/// being handed over may have gone out.
pub fn recover(db: &Database) {
    for mut draft in all(db) {
        draft.problem = match draft.state {
            State::Draft => continue,
            State::Waiting => Some("NOVA wurde beendet, bevor die Mail rausging. Sie wurde nicht gesendet.".into()),
            State::Sending => Some(UNSURE.into()),
        };
        draft.state = State::Draft;
        let _ = store(db, &draft);
    }
}

pub const UNSURE: &str = "Ob die Mail noch rausging, ist unklar. Schau kurz unter „Gesendet“ nach, bevor du sie noch einmal schickst.";

// ---------------------------------------------------------------------------
// Answering
// ---------------------------------------------------------------------------

pub fn reply(account: &Account, mail: &Opened, spot: Option<Spot>, everyone: bool, text: &str) -> Draft {
    let me = |person: &Person| person.address.eq_ignore_ascii_case(&account.address);
    let mut to: Vec<Person> = if mail.reply_to.is_empty() { vec![mail.from.clone()] } else { mail.reply_to.clone() };
    // Answering one's own mail goes to whom it was for.
    if to.iter().all(me) && !mail.to.is_empty() {
        to = mail.to.clone();
    }
    let mut cc = Vec::new();
    if everyone {
        for person in mail.to.iter().chain(&mail.cc) {
            if !me(person) && !to.iter().chain(&cc).any(|known: &Person| known.address.eq_ignore_ascii_case(&person.address)) {
                cc.push(person.clone());
            }
        }
    }
    let mut references: Vec<String> = mail.references.iter().rev().take(20).rev().cloned().collect();
    if !mail.message_id.is_empty() {
        references.push(mail.message_id.clone());
    }
    let answered = mail.subject.trim();
    let again = answered.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("re:") || start.eq_ignore_ascii_case("aw:"));
    Draft {
        id: storage::new_id("mail"),
        account: account.id.clone(),
        to: typed(&to),
        cc: typed(&cc),
        subject: if again { answered.to_string() } else { format!("Re: {answered}").trim().to_string() },
        text: with_signature(text, account),
        quote: true,
        answers: Some(Answers {
            message_id: mail.message_id.clone(),
            references,
            who: mail.from.called().to_string(),
            date: mail.date.unwrap_or(0),
            text: cut(&html::to_text(&mail.body, false, true), MOST_QUOTE),
            people: [&mail.from].into_iter().chain(&mail.to).chain(&mail.cc).map(|person| person.address.clone()).chain([account.address.clone()]).collect(),
            spot,
        }),
        changed: storage::now_millis(),
        ..Draft::default()
    }
}

pub fn with_signature(text: &str, account: &Account) -> String {
    let signature = account.signature.trim();
    if signature.is_empty() || text.trim_end().ends_with(signature) {
        text.to_string()
    } else {
        format!("{}\n\n{signature}", text.trim_end())
    }
}

/// People as one could have typed them. A name with a comma needs its quotes.
pub fn typed(people: &[Person]) -> String {
    let one = |person: &Person| {
        let name: String = person.name.chars().filter(|c| !matches!(c, '"' | '\\' | '<' | '>')).collect();
        if name.trim().is_empty() {
            person.address.clone()
        } else if name.contains([',', ';', '@', '(', ')']) {
            format!("\"{}\" <{}>", name.trim(), person.address)
        } else {
            format!("{} <{}>", name.trim(), person.address)
        }
    };
    people.iter().map(one).collect::<Vec<_>>().join(", ")
}

// ---------------------------------------------------------------------------
// Recipients
// ---------------------------------------------------------------------------

/// "Max <max@example.com>, anna@example.com" as people. The error names what isn't one.
pub fn recipients(typed: &str) -> Result<Vec<Person>, String> {
    let mut parts = vec![String::new()];
    let (mut quoted, mut inside) = (false, false);
    for c in visible(typed).chars() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => inside = true,
            '>' if !quoted => inside = false,
            _ => {}
        }
        if matches!(c, ',' | ';' | '\n') && !quoted && !inside {
            parts.push(String::new());
        } else if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    let mut people: Vec<Person> = Vec::new();
    for part in parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()) {
        let person = person(part).ok_or_else(|| format!("„{}“ ist keine Mail-Adresse.", cut(&one_line(part), 60)))?;
        if !people.iter().any(|known| known.address.eq_ignore_ascii_case(&person.address)) {
            people.push(person);
        }
    }
    Ok(people)
}

fn person(part: &str) -> Option<Person> {
    let (name, address) = match part.rsplit_once('<') {
        Some((name, rest)) => (name.trim().trim_matches('"').trim(), rest.strip_suffix('>')?.trim()),
        None => ("", part),
    };
    let (local, domain) = address.rsplit_once('@')?;
    // As it really travels: "müller.de" becomes "xn--mller-kva.de".
    let url::Host::Domain(domain) = url::Host::parse(domain).ok()? else { return None };
    if !domain.contains('.') || !local.is_ascii() {
        return None;
    }
    let address = format!("{local}@{domain}");
    address.parse::<lettre::Address>().ok()?;
    Some(Person { name: cut(&one_line(name), 80), address })
}

// ---------------------------------------------------------------------------
// The finished letter
// ---------------------------------------------------------------------------

/// A mail ready to go: these very bytes are what the user confirms.
#[derive(Debug, Clone)]
pub struct Letter {
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub subject: String,
    /// Everything the mail says, with what it quotes.
    pub text: String,
    pub envelope: lettre::address::Envelope,
    pub raw: Vec<u8>,
}

/// The whole text as it will be sent.
pub fn full_text(draft: &Draft) -> String {
    let own = visible(&draft.text).trim_end().to_string();
    match &draft.answers {
        Some(answers) if draft.quote && !answers.text.trim().is_empty() => {
            let when = if answers.date > 0 { format!("Am {} schrieb", local_date(answers.date)) } else { "Es schrieb".into() };
            let quoted: String = answers.text.lines().map(|line| if line.is_empty() || line.starts_with('>') { format!(">{line}\n") } else { format!("> {line}\n") }).collect();
            format!("{own}\n\n{when} {}:\n{}", one_line(&answers.who), quoted.trim_end())
        }
        _ => own,
    }
}

/// "30.11.2026 um 18:04", in the PC's time.
pub fn local_date(millis: i64) -> String {
    let date = mail_parser::DateTime::from_timestamp(millis / 1000 + local_offset());
    format!("{:02}.{:02}.{} um {:02}:{:02}", date.day, date.month, date.year, date.hour, date.minute)
}

/// How far the PC's clock is from UTC right now, in seconds.
fn local_offset() -> i64 {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        // SAFETY: fills and returns a plain struct.
        let t = unsafe { GetLocalTime() };
        let local = mail_parser::DateTime { year: t.wYear, month: t.wMonth as u8, day: t.wDay as u8, hour: t.wHour as u8, minute: t.wMinute as u8, second: t.wSecond as u8, tz_before_gmt: false, tz_hour: 0, tz_minute: 0 };
        let apart = local.to_timestamp() - storage::now_millis() / 1000;
        // Zones are whole quarters of an hour apart; the rest is the moment between the two clocks.
        (apart as f64 / 900.0).round() as i64 * 900
    }
    #[cfg(not(windows))]
    0
}

pub fn letter(account: &Account, draft: &Draft) -> Result<Letter, String> {
    let (to, cc, bcc) = (recipients(&draft.to)?, recipients(&draft.cc)?, recipients(&draft.bcc)?);
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err("Es fehlt noch, an wen die Mail geht.".into());
    }
    if to.len() + cc.len() + bcc.len() > MOST_PEOPLE {
        return Err(format!("NOVA schickt eine Mail an höchstens {MOST_PEOPLE} Leute auf einmal."));
    }
    let text = full_text(draft);
    if text.trim().is_empty() {
        return Err("Die Mail ist noch leer.".into());
    }
    let subject = one_line(&draft.subject);
    let message_id = new_message_id(account)?;
    let message = build(account, draft, (&to, &cc, &bcc), &subject, &text, &message_id, false)?;
    Ok(Letter { envelope: message.envelope().clone(), raw: message.formatted(), to, cc, bcc, subject, text })
}

/// The draft as a message for the mailbox's own drafts folder, however unfinished it is.
pub fn unfinished(account: &Account, draft: &Draft) -> Result<(String, Vec<u8>), String> {
    let some = |typed: &str| recipients(typed).unwrap_or_default();
    let message_id = new_message_id(account)?;
    let message = build(account, draft, (&some(&draft.to), &some(&draft.cc), &some(&draft.bcc)), &one_line(&draft.subject), &full_text(draft), &message_id, true)?;
    Ok((message_id, message.formatted()))
}

fn new_message_id(account: &Account) -> Result<String, String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "Das hat nicht geklappt.".to_string())?;
    let domain = account.address.rsplit('@').next().filter(|d| d.is_ascii()).unwrap_or("nova.invalid");
    Ok(format!("{}@{domain}", random.iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

type People<'a> = (&'a [Person], &'a [Person], &'a [Person]);

fn build(account: &Account, draft: &Draft, (to, cc, bcc): People, subject: &str, text: &str, message_id: &str, unfinished: bool) -> Result<Message, String> {
    let mailbox = |person: &Person| -> Result<Mailbox, String> {
        let address = person.address.parse().map_err(|_| format!("„{}“ ist keine Mail-Adresse.", person.address))?;
        Ok(Mailbox::new((!person.name.is_empty()).then(|| person.name.clone()), address))
    };
    let from = mailbox(&Person { name: one_line(&account.name), address: account.address.clone() })?;
    let mut message = Message::builder().from(from.clone()).subject(subject).message_id(Some(format!("<{message_id}>"))).date_now();
    for person in to {
        message = message.to(mailbox(person)?);
    }
    for person in cc {
        message = message.cc(mailbox(person)?);
    }
    for person in bcc {
        message = message.bcc(mailbox(person)?);
    }
    if let Some(answers) = draft.answers.as_ref().filter(|a| !a.message_id.is_empty()) {
        message = message.in_reply_to(format!("<{}>", answers.message_id)).references(answers.references.iter().map(|id| format!("<{id}>")).collect::<Vec<_>>().join(" "));
    }
    if unfinished {
        // A draft without anybody to send it to still needs an envelope; this one never travels.
        let itself = lettre::address::Envelope::new(Some(from.email.clone()), vec![from.email]).map_err(|_| "Das hat nicht geklappt.".to_string())?;
        message = message.envelope(itself).keep_bcc();
    }
    message.header(ContentType::TEXT_PLAIN).body(text.replace('\n', "\r\n")).map_err(|_| "Aus diesem Entwurf ließ sich keine Mail machen.".into())
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::account::{Kind, Security, Server};
    use super::super::read;
    use super::*;

    pub fn account() -> Account {
        let server = |port| Server { host: "127.0.0.1".into(), port, security: Security::Plain };
        Account { id: "a1".into(), kind: Kind::Other, address: "luca@example.com".into(), name: "Luca Ü.".into(), user: "luca".into(), imap: server(1), smtp: server(2), imap_pin: None, smtp_pin: None, signature: String::new() }
    }

    fn draft(to: &str, subject: &str, text: &str) -> Draft {
        Draft { id: "mail-1".into(), account: "a1".into(), to: to.into(), subject: subject.into(), text: text.into(), ..Draft::default() }
    }

    #[test]
    fn reads_recipients_as_people_type_them() {
        let people = recipients("Max <max@example.com>; \"Müller, Anna\" <anna@müller.de>, max@EXAMPLE.com\n info@example.org,").unwrap();
        let seen: Vec<(&str, &str)> = people.iter().map(|p| (p.name.as_str(), p.address.as_str())).collect();
        assert_eq!(seen, [("Max", "max@example.com"), ("Müller, Anna", "anna@xn--mller-kva.de"), ("", "info@example.org")]);
        assert_eq!(recipients(&typed(&people)).unwrap(), people, "written out and read again");
        for bad in ["max", "max@localhost", "a b@example.com", "<max@example.com", "x <>", "max@192.168.1.1"] {
            assert!(recipients(bad).is_err(), "accepted {bad}");
        }
        assert!(recipients("  , ;").unwrap().is_empty());
    }

    #[test]
    fn nothing_typed_becomes_another_header() {
        let mut sly = draft("Max\r\nBcc: spy@evil.example\r\n <max@example.com>", "Hi\r\nBcc: spy@evil.example\r\n\r\nText", "Hallo\r\n.\r\nBcc: auch@evil.example");
        sly.answers = Some(Answers { message_id: "x@y".into(), references: vec!["x@y".into()], ..Answers::default() });
        let letter = letter(&account(), &sly);
        // The line break splits the recipient into parts that aren't addresses.
        assert!(letter.is_err());
        sly.to = "\"Max\r\nBcc: spy@evil.example\" <max@example.com>".into();
        let letter = super::letter(&account(), &sly).unwrap();
        assert_eq!(letter.envelope.to().len(), 1);
        let raw = String::from_utf8(letter.raw).unwrap();
        let (headers, _) = raw.split_once("\r\n\r\n").unwrap();
        assert!(!headers.lines().any(|line| line.to_lowercase().starts_with("bcc")), "{headers}");
        assert!(headers.contains("In-Reply-To: <x@y>") && headers.contains("References: <x@y>"));
    }

    #[test]
    fn hidden_copies_stay_hidden() {
        let letter = letter(&account(), &Draft { bcc: "geheim@example.net".into(), ..draft("max@example.com", "Ünser Plan", "Grüße") }).unwrap();
        assert_eq!(letter.envelope.to().len(), 2);
        let raw = String::from_utf8(letter.raw).unwrap();
        assert!(!raw.contains("geheim"), "{raw}");
        let read = read::open(raw.as_bytes()).unwrap();
        assert_eq!((read.subject.as_str(), read.from.name.as_str()), ("Ünser Plan", "Luca Ü."));
        assert_eq!(html::to_text(&read.body, false, true), "Grüße");
        // In the user's own drafts folder they are kept, or the copy would lose them.
        let (_, own) = unfinished(&account(), &Draft { bcc: "geheim@example.net".into(), ..draft("", "", "") }).unwrap();
        assert!(String::from_utf8(own).unwrap().contains("geheim"));
    }

    #[test]
    fn an_answer_stays_in_its_conversation() {
        let mail = read::open(b"From: Max <max@example.com>\r\nTo: Luca <LUCA@example.com>, Anna <anna@example.com>\r\nCc: max@example.com\r\nSubject: AW: Treffen\r\nMessage-ID: <drei@x>\r\nReferences: <eins@x> <zwei@x>\r\nDate: Mon, 30 Nov 2026 12:00:00 +0000\r\n\r\nFreitag?\r\n\r\n> Wann?").unwrap();
        let answer = reply(&account(), &mail, None, true, "Passt!");
        assert_eq!((answer.to.as_str(), answer.cc.as_str(), answer.subject.as_str()), ("Max <max@example.com>", "Anna <anna@example.com>", "AW: Treffen"));
        let text = full_text(&answer);
        assert!(text.starts_with("Passt!\n\nAm 30.11.2026 um ") && text.ends_with("schrieb Max:\n> Freitag?\n>\n>> Wann?"), "{text}");
        let raw = String::from_utf8(letter(&account(), &answer).unwrap().raw).unwrap();
        assert!(raw.contains("In-Reply-To: <drei@x>") && raw.contains("References: <eins@x> <zwei@x> <drei@x>"), "{raw}");
        assert_eq!(full_text(&Draft { quote: false, ..answer }), "Passt!");
        // Without "all", only the sender; and a Reply-To wins over the sender.
        assert_eq!(reply(&account(), &mail, None, false, "").cc, "");
        let listed = read::open(b"From: a@b.de\r\nReply-To: liste@c.de\r\nSubject: x\r\n\r\ny").unwrap();
        let answer = reply(&account(), &listed, None, false, "");
        assert_eq!((answer.to.as_str(), answer.subject.as_str()), ("liste@c.de", "Re: x"));
    }

    #[test]
    fn drafts_are_kept_and_can_not_change_on_their_way() {
        let db = Database::in_memory_for_tests();
        let first = edit(&db, Edit { account: "a1".into(), to: "max@example.com".into(), text: "eins".into(), quote: true, ..Edit::default() }).unwrap();
        assert!(!first.quote, "nothing to quote in a new mail");
        let again = edit(&db, Edit { id: Some(first.id.clone()), text: "zwei".into(), ..Edit::default() }).unwrap();
        assert_eq!((again.id.as_str(), all(&db).len()), (first.id.as_str(), 1));
        store(&db, &Draft { state: State::Waiting, ..again.clone() }).unwrap();
        assert!(edit(&db, Edit { id: Some(first.id.clone()), ..Edit::default() }).is_err());
        assert!(edit(&db, Edit { id: Some("mail-unknown".into()), ..Edit::default() }).is_err());
        // NOVA was closed in those ten seconds: it's a draft again, and says so.
        recover(&db);
        let back = load(&db, &first.id).unwrap();
        assert!(back.state == State::Draft && back.problem.unwrap().contains("nicht gesendet"));
        remove(&db, &first.id).unwrap();
        assert!(all(&db).is_empty() && load(&db, &first.id).is_none());
        assert!(load(&db, "../x").is_none());
    }

    #[test]
    fn says_what_is_missing() {
        let fails = |draft: Draft| letter(&account(), &draft).unwrap_err();
        assert!(fails(draft("", "x", "y")).contains("an wen"));
        assert!(fails(draft("max", "x", "y")).contains("„max“"));
        assert!(fails(draft("max@example.com", "x", " \n")).contains("leer"));
        let many: Vec<String> = (0..51).map(|i| format!("p{i}@example.com")).collect();
        assert!(fails(draft(&many.join(","), "x", "y")).contains("höchstens 50"));
    }
}
