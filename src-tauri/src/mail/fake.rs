//! A mail server for the tests, inside the test itself: IMAP and SMTP on a free port of this
//! PC. It remembers every command, so a test can also say what was *not* asked.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::account::{Account, Kind, Security, Server};

pub const PASSWORD: &str = "richtig";

#[derive(Debug, Clone)]
pub struct FakeMail {
    pub uid: u32,
    pub flags: Vec<String>,
    pub raw: Vec<u8>,
}

#[derive(Default)]
pub struct World {
    pub folders: BTreeMap<String, (String, Vec<FakeMail>)>,
    pub log: Vec<String>,
    pub sent: Vec<(Vec<String>, String)>,
    pub validity: u32,
    next_uid: u32,
}

#[derive(Clone, Copy)]
pub struct Options {
    pub can: &'static str,
    /// Closes each connection after so many commands.
    pub hang_up_after: usize,
    /// Reads the mail's text and is gone without an answer.
    pub vanish_after_data: bool,
    pub refuse: &'static str,
}

impl Default for Options {
    fn default() -> Self {
        Self { can: "IMAP4rev1 MOVE UIDPLUS SPECIAL-USE", hang_up_after: usize::MAX, vanish_after_data: false, refuse: "" }
    }
}

#[derive(Clone)]
pub struct Fake {
    pub world: Arc<Mutex<World>>,
    pub account: Account,
    pub connections: Arc<AtomicUsize>,
}

pub fn mail(from: &str, subject: &str, text: &str) -> String {
    format!("From: {from}\r\nTo: Luca <luca@example.com>\r\nSubject: {subject}\r\nMessage-ID: <{}@example.com>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{text}", subject.replace(|c: char| !c.is_ascii_alphanumeric(), "-"))
}

impl Fake {
    pub fn new(options: Options) -> Fake {
        let mut folders = BTreeMap::new();
        for (name, what) in [("INBOX", ""), ("Archiv", "\\Archive"), ("Entw&APw-rfe", "\\Drafts"), ("Gesendet", "\\Sent"), ("Papierkorb", "\\Trash")] {
            folders.insert(name.to_string(), (what.to_string(), Vec::new()));
        }
        let world = Arc::new(Mutex::new(World { folders, validity: 7, next_uid: 100, ..World::default() }));
        let connections = Arc::new(AtomicUsize::new(0));
        let serve = |talk: fn(TcpStream, &Mutex<World>, Options) -> std::io::Result<()>| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let (world, connections) = (world.clone(), connections.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let world = world.clone();
                    connections.fetch_add(1, Ordering::SeqCst);
                    std::thread::spawn(move || talk(stream, &world, options));
                }
            });
            Server { host: "127.0.0.1".into(), port, security: Security::Plain }
        };
        let (imap, smtp) = (serve(imap), serve(smtp));
        let account = Account { id: "a1".into(), kind: Kind::Other, address: "luca@example.com".into(), name: "Luca".into(), user: "luca".into(), imap, smtp, imap_pin: None, smtp_pin: None, signature: String::new() };
        Fake { world, account, connections }
    }

    pub fn put(&self, folder: &str, raw: &str, flags: &[&str]) -> u32 {
        let mut world = self.world.lock().unwrap();
        world.next_uid += 1;
        let uid = world.next_uid;
        world.folders.get_mut(folder).unwrap().1.push(FakeMail { uid, flags: flags.iter().map(|f| f.to_string()).collect(), raw: raw.as_bytes().to_vec() });
        uid
    }

    /// The subjects in a folder, each with its flags.
    pub fn lies_in(&self, folder: &str) -> Vec<(String, Vec<String>)> {
        self.world.lock().unwrap().folders[folder].1.iter().map(|m| (super::read::open(&m.raw).unwrap().subject, m.flags.clone())).collect()
    }

    pub fn log(&self) -> Vec<String> {
        self.world.lock().unwrap().log.clone()
    }
}

/// One command, with its literals already asked for and put in quotes.
fn command(reader: &mut BufReader<TcpStream>, out: &mut TcpStream) -> std::io::Result<Option<(String, Vec<u8>)>> {
    let mut whole = String::new();
    let mut literal = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let size = line.strip_suffix('}').and_then(|l| l.rsplit_once('{')).and_then(|(_, n)| n.parse::<usize>().ok());
        let Some(size) = size else {
            whole.push_str(line);
            return Ok(Some((whole, literal)));
        };
        whole.push_str(&line[..line.rfind('{').unwrap()]);
        out.write_all(b"+ weiter\r\n")?;
        literal = vec![0; size];
        reader.read_exact(&mut literal)?;
        if !whole.contains(" APPEND ") {
            whole.push_str(&format!("\"{}\"", String::from_utf8_lossy(&literal)));
        }
    }
}

/// `a "b c" (d e)` as pieces; quotes are resolved, brackets stay together.
fn pieces(text: &str) -> Vec<String> {
    let (mut out, mut now, mut quoted, mut deep, mut escaped) = (Vec::new(), String::new(), false, 0, false);
    for c in text.chars() {
        match c {
            _ if escaped => {
                now.push(c);
                escaped = false;
            }
            '\\' if quoted => escaped = true,
            '"' if deep == 0 => quoted = !quoted,
            ' ' if !quoted && deep == 0 => out.push(std::mem::take(&mut now)),
            _ => {
                deep += i32::from(c == '(') - i32::from(c == ')');
                now.push(c);
            }
        }
    }
    out.push(now);
    out
}

fn within(set: &str, number: u32) -> bool {
    set.split(',').any(|part| match part.split_once(':') {
        Some((from, to)) => (from.parse().unwrap_or(0)..=to.parse().unwrap_or(u32::MAX)).contains(&number),
        None => part.parse() == Ok(number),
    })
}

fn matches(mail: &FakeMail, keys: &[String]) -> bool {
    let has = |flag: &str| mail.flags.iter().any(|f| f == flag);
    let read = super::read::open(&mail.raw).unwrap();
    let text = format!("{} {} {} {}", read.from.full(), read.subject, super::html::to_text(&read.body, false, true), String::from_utf8_lossy(&mail.raw)).to_lowercase();
    let mut keys = keys.iter();
    while let Some(key) = keys.next() {
        let fits = match key.as_str() {
            "CHARSET" => keys.next().is_some(),
            "UNSEEN" => !has("\\Seen"),
            "FLAGGED" => has("\\Flagged"),
            "UNDELETED" => !has("\\Deleted"),
            "TEXT" | "X-GM-RAW" => keys.next().is_some_and(|word| text.contains(&word.to_lowercase())),
            "HEADER" => keys.nth(1).is_some_and(|id| read.message_id == *id),
            other => panic!("the fake server doesn't know {other}"),
        };
        if !fits {
            return false;
        }
    }
    true
}

fn imap(stream: TcpStream, world: &Mutex<World>, options: Options) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut open = String::new();
    let mut count = 0;
    out.write_all(b"* OK bereit\r\n")?;
    while let Some((line, literal)) = command(&mut reader, &mut out)? {
        let (tag, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let mut world = world.lock().unwrap();
        world.log.push(rest.to_string());
        count += 1;
        if count > options.hang_up_after {
            return Ok(());
        }
        let mut words = pieces(rest);
        let by_uid = words[0] == "UID";
        if by_uid {
            words.remove(0);
        }
        let mut say = String::new();
        let mut bytes: Vec<u8> = Vec::new();
        let mut result = "OK fertig".to_string();
        let validity = world.validity;
        match words[0].as_str() {
            "CAPABILITY" => say = format!("* CAPABILITY {}\r\n", options.can),
            "NOOP" => {}
            "STARTTLS" => result = "BAD kenne ich nicht".into(),
            "LOGIN" if words[2] == PASSWORD => {}
            "LOGIN" => result = "NO [AUTHENTICATIONFAILED] geheime Einzelheiten".into(),
            "LIST" => {
                for (name, (what, _)) in &world.folders {
                    let what = if options.can.contains("SPECIAL-USE") { what } else { "" };
                    say.push_str(&format!("* LIST (\\HasNoChildren {what}) \"/\" \"{name}\"\r\n"));
                }
            }
            "SELECT" => match world.folders.get(&words[1]) {
                Some((_, mails)) => {
                    open = words[1].clone();
                    say = format!("* {} EXISTS\r\n* 0 RECENT\r\n* FLAGS (\\Seen)\r\n* OK [UIDVALIDITY {validity}] x\r\n", mails.len());
                }
                None => result = "NO gibt es nicht".into(),
            },
            "SEARCH" => {
                let found: Vec<String> = world.folders[&open].1.iter().filter(|m| matches(m, &words[1..])).map(|m| m.uid.to_string()).collect();
                say = format!("* SEARCH {}\r\n", found.join(" ")).replace(" \r\n", "\r\n");
            }
            "FETCH" => {
                for (i, m) in world.folders[&open].1.iter().enumerate() {
                    let seq = i as u32 + 1;
                    if !within(&words[1], if by_uid { m.uid } else { seq }) {
                        continue;
                    }
                    bytes.extend(format!("* {seq} FETCH (UID {} FLAGS ({}) RFC822.SIZE {}", m.uid, m.flags.join(" "), m.raw.len()).bytes());
                    bytes.extend(format!(" INTERNALDATE \"01-Dec-2026 10:{:02}:00 +0100\"", m.uid % 60).bytes());
                    if words[2].contains("BODY") {
                        assert!(words[2].contains("BODY.PEEK[]"), "everything else marks the mail as read: {}", words[2]);
                        let most = words[2].split_once("<0.").and_then(|(_, n)| n.split('>').next()).and_then(|n| n.parse().ok());
                        let part = &m.raw[..most.unwrap_or(m.raw.len()).min(m.raw.len())];
                        bytes.extend(format!(" BODY[]{} {{{}}}\r\n", if most.is_some() { "<0>" } else { "" }, part.len()).bytes());
                        bytes.extend(part);
                    }
                    bytes.extend(b")\r\n");
                }
            }
            "STORE" => {
                let (on, flag) = (words[2].starts_with('+'), words[3].trim_matches(['(', ')']).to_string());
                for m in world.folders.get_mut(&open).unwrap().1.iter_mut().filter(|m| within(&words[1], m.uid)) {
                    m.flags.retain(|f| *f != flag);
                    if on {
                        m.flags.push(flag.clone());
                    }
                }
            }
            "COPY" | "MOVE" if !world.folders.contains_key(&words[2]) => result = "NO [TRYCREATE] gibt es nicht".into(),
            "COPY" | "MOVE" => {
                let taken: Vec<FakeMail> = world.folders[&open].1.iter().filter(|m| within(&words[1], m.uid)).cloned().collect();
                for mut m in taken {
                    if words[0] == "MOVE" {
                        world.folders.get_mut(&open).unwrap().1.retain(|other| other.uid != m.uid);
                        say.push_str("* 1 EXPUNGE\r\n");
                    }
                    world.next_uid += 1;
                    m.uid = world.next_uid;
                    world.folders.get_mut(&words[2]).unwrap().1.push(m);
                }
            }
            "EXPUNGE" => {
                assert!(by_uid, "a plain EXPUNGE would also remove other mails");
                world.folders.get_mut(&open).unwrap().1.retain(|m| !(within(&words[1], m.uid) && m.flags.iter().any(|f| f == "\\Deleted")));
            }
            "APPEND" => {
                world.next_uid += 1;
                let mail = FakeMail { uid: world.next_uid, flags: words[2].trim_matches(['(', ')']).split(' ').map(str::to_string).collect(), raw: literal };
                world.folders.get_mut(&words[1]).unwrap().1.push(mail);
            }
            other => panic!("the fake server doesn't know {other}"),
        }
        out.write_all(say.as_bytes())?;
        out.write_all(&bytes)?;
        out.write_all(format!("{tag} {result}\r\n").as_bytes())?;
    }
    Ok(())
}

fn smtp(stream: TcpStream, world: &Mutex<World>, options: Options) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut people = Vec::new();
    out.write_all(b"220 bereit\r\n")?;
    let mut line = String::new();
    while reader.read_line(&mut line)? > 0 {
        let said = std::mem::take(&mut line).trim_end().to_string();
        world.lock().unwrap().log.push(format!("SMTP {said}"));
        let answer = match said.split([' ', ':']).next().unwrap_or_default() {
            "EHLO" => "250-hallo\r\n250 AUTH PLAIN LOGIN",
            "AUTH" => {
                use base64::Engine;
                let right = base64::engine::general_purpose::STANDARD.encode(format!("\0luca\0{PASSWORD}"));
                if said.ends_with(&right) { "235 ok" } else { "535 geheime Einzelheiten" }
            }
            "MAIL" => "250 ok",
            "RCPT" if !options.refuse.is_empty() && said.contains(options.refuse) => "550 kenne ich nicht",
            "RCPT" => {
                people.push(said.split(['<', '>']).nth(1).unwrap_or_default().to_string());
                "250 ok"
            }
            "DATA" => {
                out.write_all(b"354 los\r\n")?;
                let mut text = String::new();
                while !text.ends_with("\r\n.\r\n") {
                    reader.read_line(&mut text)?;
                }
                if options.vanish_after_data {
                    return Ok(());
                }
                world.lock().unwrap().sent.push((std::mem::take(&mut people), text.trim_end_matches(".\r\n").to_string()));
                "250 angenommen"
            }
            "QUIT" => "221 bis dann",
            _ => "502 kenne ich nicht",
        };
        out.write_all(answer.as_bytes())?;
        out.write_all(b"\r\n")?;
    }
    Ok(())
}
