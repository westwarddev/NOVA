//! The whole way to a mail server and back, against the fake one.

use std::sync::atomic::Ordering;
use std::time::Duration;

use super::account::{Account, Kind, Security};
use super::compose::{self, Draft};
use super::fake::{mail, Fake, Options, PASSWORD};
use super::html;
use super::imap::{on_server, Cache, Filter, Found, Mailbox, Mark, Page, Place, Spot, QUICK};
use super::net::Fault;
use super::read;
use super::smtp;

fn mailbox(password: &'static str) -> Mailbox {
    Mailbox::new(Box::new(move || Some(password.to_string())))
}

async fn page(mailbox: &Mailbox, account: &Account, filter: Filter, skip: u32, most: u32) -> Result<Page, Fault> {
    on_server!(mailbox, account, QUICK, live => live.page(&mailbox.cache, Place::Inbox, filter, skip, most))
}

async fn find(mailbox: &Mailbox, account: &Account, words: &str) -> Vec<String> {
    let found: Result<Vec<Found>, Fault> = on_server!(mailbox, account, QUICK, live => live.look_for(&mailbox.cache, words, 40));
    subjects(&found.unwrap())
}

fn subjects(found: &[Found]) -> Vec<String> {
    found.iter().map(|f| f.head.subject.clone()).collect()
}

fn three(options: Options) -> Fake {
    let fake = Fake::new(options);
    fake.put("INBOX", &mail("Max <max@example.com>", "Alt", "Guten Tag"), &["\\Seen"]);
    fake.put("INBOX", &mail("Anna <anna@example.com>", "Mitte", "Viele Grüße"), &["\\Flagged"]);
    fake.put("INBOX", &mail("news@shop.example", "Neu", "Sale \"heute\""), &[]);
    fake
}

#[tokio::test]
async fn lists_newest_first_and_never_marks_anything_as_read() {
    let (fake, mailbox) = (three(Options::default()), mailbox(PASSWORD));
    let first = page(&mailbox, &fake.account, Filter::All, 0, 2).await.unwrap();
    assert_eq!((subjects(&first.found), first.next, first.unread), (vec!["Neu".into(), "Mitte".into()], Some(2), Some(2)));
    assert_eq!((first.found[1].flags.starred, first.found[1].flags.seen, first.found[1].head.from.name.as_str()), (true, false, "Anna"));
    let rest = page(&mailbox, &fake.account, Filter::All, 2, 2).await.unwrap();
    assert_eq!((subjects(&rest.found), rest.next), (vec!["Alt".into()], None));
    assert_eq!(subjects(&page(&mailbox, &fake.account, Filter::Unread, 0, 1).await.unwrap().found), ["Neu"]);
    assert_eq!(subjects(&page(&mailbox, &fake.account, Filter::Starred, 0, 9).await.unwrap().found), ["Mitte"]);

    let spot = first.found[0].spot.clone();
    let (raw, flags, cut) = on_server!(mailbox, &fake.account, QUICK, live => live.raw(&mailbox.cache, &spot)).unwrap();
    assert_eq!(html::to_text(&read::open(&raw).unwrap().body, false, true), "Sale \"heute\"");
    assert!(!flags.seen && !cut);
    let log = fake.log().join("\n");
    assert!(!log.contains("STORE") && !log.contains("BODY[]"), "{log}");
    assert_eq!(fake.connections.load(Ordering::SeqCst), 1, "one connection for all of it");
    // Heads that are known are not fetched again.
    assert_eq!(log.matches("<0.24576>").count(), 2, "{log}");
}

#[tokio::test]
async fn searches_on_the_server_with_umlauts_and_quotes() {
    let (fake, mailbox) = (three(Options::default()), mailbox(PASSWORD));
    fake.put("Archiv", &mail("Max <max@example.com>", "Abgelegt", "Grüße aus Köln"), &[]);
    assert_eq!(find(&mailbox, &fake.account, "grüße").await.len(), 2);
    assert_eq!(find(&mailbox, &fake.account, "grüße köln max").await, ["Abgelegt"]);
    assert_eq!(find(&mailbox, &fake.account, "\"heute\"").await, ["Neu"]);
    assert!(find(&mailbox, &fake.account, "  ").await.is_empty());
    // Whatever is typed stays a word to look for.
    assert!(find(&mailbox, &fake.account, "x\r\nA1 LOGOUT\" DELETED").await.is_empty());
    assert!(fake.log().iter().all(|line| !line.starts_with("LOGOUT")));
}

#[tokio::test]
async fn gmail_searches_everything_the_way_gmail_does() {
    let fake = Fake::new(Options { can: "IMAP4rev1 MOVE X-GM-EXT-1 SPECIAL-USE", ..Options::default() });
    fake.world.lock().unwrap().folders.insert("[Gmail]/Alle Nachrichten".into(), ("\\All".into(), Vec::new()));
    fake.put("[Gmail]/Alle Nachrichten", &mail("a@b.de", "Rechnung", "für Mai"), &[]);
    assert_eq!(find(&mailbox(PASSWORD), &fake.account, "für mai").await, ["Rechnung"]);
    let log = fake.log().join("\n");
    assert!(log.contains("UID SEARCH CHARSET UTF-8 UNDELETED X-GM-RAW \"für mai\""), "{log}");
}

#[tokio::test]
async fn moves_marks_and_takes_it_back() {
    for can in ["IMAP4rev1 MOVE SPECIAL-USE", "IMAP4rev1 UIDPLUS", "IMAP4rev1"] {
        let (fake, mailbox) = (three(Options { can, ..Options::default() }), mailbox(PASSWORD));
        let found = page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap().found;
        let spot = found[2].spot.clone();
        on_server!(mailbox, &fake.account, QUICK, live => live.mark(&spot, Mark::Starred, true)).unwrap();
        on_server!(mailbox, &fake.account, QUICK, live => live.mark(&spot, Mark::Seen, false)).unwrap();
        let target: Result<String, Fault> = on_server!(mailbox, &fake.account, QUICK, live => async { live.folder(Place::Trash) });
        let target = target.unwrap();
        assert_eq!(target, "Papierkorb", "also by its name alone ({can})");
        on_server!(mailbox, &fake.account, QUICK, live => live.move_to(&spot, &target)).unwrap();
        assert_eq!(subjects(&page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap().found), ["Neu", "Mitte"], "{can}");
        assert!(fake.lies_in("Papierkorb")[0].1.contains(&"\\Flagged".to_string()));
        // Taking it back finds it by its Message-ID, wherever it has a new number now.
        let there = on_server!(mailbox, &fake.account, QUICK, live => live.with_message_id(&target, &found[2].head.message_id)).unwrap();
        on_server!(mailbox, &fake.account, QUICK, live => live.move_to(&there[0], "INBOX")).unwrap();
        assert_eq!(page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap().found.len(), 3, "{can}");
    }
}

#[tokio::test]
async fn a_renumbered_folder_never_hits_the_wrong_mail() {
    let (fake, mailbox) = (three(Options::default()), mailbox(PASSWORD));
    let spot = Spot { validity: 6, ..page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap().found[0].spot.clone() };
    assert_eq!(on_server!(mailbox, &fake.account, QUICK, live => live.move_to(&spot, "Papierkorb")), Err(Fault::Gone));
    let gone = Spot { validity: 7, uid: 9_999, ..spot };
    assert_eq!(on_server!(mailbox, &fake.account, QUICK, live => live.raw(&mailbox.cache, &gone)).err(), Some(Fault::Gone));
    assert_eq!(fake.lies_in("INBOX").len(), 3);
}

#[tokio::test]
async fn a_wrong_password_is_said_without_the_servers_words() {
    let (fake, mailbox) = (three(Options::default()), mailbox("falsch"));
    let error = page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap_err();
    assert_eq!(error, Fault::Login);
    assert!(mailbox.refused.load(Ordering::Relaxed));
    for kind in [Kind::Gmail, Kind::Proton, Kind::Other] {
        let said = error.say(kind);
        assert!(!said.contains("falsch") && !said.contains("geheim"), "{said}");
    }
    let failure = smtp::send(&fake.account, "falsch", &letter(&fake.account)).unwrap_err();
    assert_eq!((failure.fault, failure.unsure), (Fault::Login, false));
}

#[tokio::test]
async fn no_password_without_encryption() {
    let mut fake = three(Options::default());
    fake.account.imap.security = Security::Starttls;
    fake.account.smtp.security = Security::Starttls;
    assert_eq!(page(&mailbox(PASSWORD), &fake.account, Filter::All, 0, 9).await.unwrap_err(), Fault::NoEncryption);
    let account = fake.account.clone();
    assert_eq!(tokio::task::spawn_blocking(move || smtp::check(&account, PASSWORD)).await.unwrap(), Err(Fault::NoEncryption));
    let log = fake.log().join("\n");
    assert!(!log.contains("LOGIN") && !log.contains("AUTH"), "{log}");
}

#[tokio::test]
async fn a_connection_that_died_is_replaced() {
    let (fake, mailbox) = (three(Options { hang_up_after: 6, ..Options::default() }), mailbox(PASSWORD));
    // LOGIN, CAPABILITY, LIST, SELECT, SEARCH, FETCH: the seventh command is one too many, but
    // a first connection that breaks is no reason to try for ever.
    assert_eq!(page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap_err(), Fault::Lost);
    assert_eq!(fake.connections.load(Ordering::SeqCst), 1);

    let (fake, mailbox) = (three(Options { hang_up_after: 8, ..Options::default() }), super::tests::mailbox(PASSWORD));
    page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap();
    assert_eq!(page(&mailbox, &fake.account, Filter::All, 0, 9).await.unwrap().found.len(), 3, "the kept one had died");
    assert_eq!(fake.connections.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_silent_server_is_not_waited_for() {
    // Takes the connection and says nothing at all.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut fake = Fake::new(Options::default());
    fake.account.imap.port = listener.local_addr().unwrap().port();
    let mailbox = mailbox(PASSWORD);
    let asked = tokio::time::timeout(Duration::from_millis(200), page(&mailbox, &fake.account, Filter::All, 0, 9)).await;
    assert!(asked.is_err());
    // Giving up in the middle left nothing behind: the next one starts anew and isn't blocked.
    fake.account.imap.port = Fake::new(Options::default()).account.imap.port;
    assert!(page(&mailbox, &fake.account, Filter::All, 0, 9).await.is_ok());
    drop(listener);
    fake.account.imap.port = 1;
    assert_eq!(page(&super::tests::mailbox(PASSWORD), &fake.account, Filter::All, 0, 9).await.unwrap_err(), Fault::Unreachable);
}

fn letter(account: &Account) -> compose::Letter {
    let original = read::open(mail("Max <max@example.com>", "Treffen", "Freitag?").as_bytes()).unwrap();
    let draft = Draft { bcc: "leise@example.net".into(), ..compose::reply(account, &original, None, false, "Passt!\n.\nBis dann") };
    compose::letter(account, &draft).unwrap()
}

#[tokio::test]
async fn sends_exactly_the_letter() {
    let fake = Fake::new(Options::default());
    smtp::send(&fake.account, PASSWORD, &letter(&fake.account)).unwrap();
    let world = fake.world.lock().unwrap();
    let (people, text) = &world.sent[0];
    assert_eq!(people, &["max@example.com", "leise@example.net"]);
    assert!(text.contains("In-Reply-To: <Treffen@example.com>") && text.contains("Subject: Re: Treffen"));
    assert!(!text.split("\r\n\r\n").next().unwrap().contains("leise"), "{text}");
    assert!(text.contains("Passt!\r\n..\r\nBis dann"), "a lone dot must not end the mail: {text}");
}

#[tokio::test]
async fn says_whether_a_mail_may_have_gone_out() {
    let refused = Fake::new(Options { refuse: "leise@", ..Options::default() });
    let failure = smtp::send(&refused.account, PASSWORD, &letter(&refused.account)).unwrap_err();
    assert!(!failure.unsure && failure.fault.say(Kind::Other).contains("Adressen"), "{failure:?}");
    assert!(refused.world.lock().unwrap().sent.is_empty(), "to nobody rather than to some");
    let vanished = Fake::new(Options { vanish_after_data: true, ..Options::default() });
    assert!(smtp::send(&vanished.account, PASSWORD, &letter(&vanished.account)).unwrap_err().unsure);
    let mut away = Fake::new(Options::default());
    away.account.smtp.port = 1;
    assert_eq!(smtp::send(&away.account, PASSWORD, &letter(&away.account)).unwrap_err(), smtp::Failure { fault: Fault::Unreachable, unsure: false });
}

#[tokio::test]
async fn keeps_a_copy_of_a_draft_in_the_mailbox() {
    let (fake, mailbox) = (Fake::new(Options::default()), mailbox(PASSWORD));
    let (id, raw) = compose::unfinished(&fake.account, &Draft { subject: "Später".into(), text: "Noch nicht fertig".into(), ..Draft::default() }).unwrap();
    let folder: Result<Option<String>, Fault> = on_server!(mailbox, &fake.account, QUICK, live => async { Ok(live.drafts()) });
    let folder = folder.unwrap().unwrap();
    on_server!(mailbox, &fake.account, QUICK, live => live.append(&folder, "(\\Seen \\Draft)", &raw)).unwrap();
    assert_eq!(fake.lies_in(&folder), [("Später".to_string(), vec!["\\Seen".to_string(), "\\Draft".to_string()])]);
    assert_eq!(on_server!(mailbox, &fake.account, QUICK, live => live.with_message_id(&folder, &id)).unwrap().len(), 1);
    let _ = Cache::default();
}
