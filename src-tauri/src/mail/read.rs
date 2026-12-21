//! A raw mail taken apart: who wrote it, what it says, what hangs on it, and what about it
//! is fishy. Everything in here was written by strangers.

use mail_parser::{Address, Message, MessageParser, MimeHeaders, PartType};
use serde::Serialize;

use super::html::{self, Block, Body};
use super::text::{cut, one_line};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Person {
    pub name: String,
    pub address: String,
}

impl Person {
    /// The name, or the address if there is none.
    pub fn called(&self) -> &str {
        if self.name.is_empty() {
            &self.address
        } else {
            &self.name
        }
    }

    pub fn full(&self) -> String {
        if self.name.is_empty() {
            self.address.clone()
        } else {
            format!("{} <{}>", self.name, self.address)
        }
    }
}

/// What the list shows of a mail.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Head {
    pub from: Person,
    pub to: Vec<Person>,
    pub subject: String,
    pub snippet: String,
    /// A little more of it, for the overview of unread mails and as a sample of one's style.
    pub start: String,
    /// When it came in, in milliseconds. The server's word, not the sender's.
    pub date: i64,
    pub attachments: bool,
    pub message_id: String,
    /// A newsletter or something else sent to many.
    pub bulk: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Attachment {
    pub name: String,
    pub size: usize,
    /// A picture that belongs into the text, like a logo.
    pub inline: bool,
    /// Something that could run when it is opened.
    pub risky: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Opened {
    pub from: Person,
    /// Where an answer goes, if that isn't the sender.
    pub reply_to: Vec<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub subject: String,
    pub date: Option<i64>,
    pub message_id: String,
    pub references: Vec<String>,
    pub body: Body,
    pub attachments: Vec<Attachment>,
    /// "name" (the sender's name pretends to be another address), "unproven" (the user's
    /// own provider found that the mail doesn't come from where it says).
    pub warnings: Vec<&'static str>,
}

fn people(address: Option<&Address>) -> Vec<Person> {
    let Some(address) = address else { return Vec::new() };
    address
        .iter()
        .filter_map(|one| {
            let address = one_line(one.address()?);
            let name = cut(&one_line(one.name().unwrap_or_default()), 80);
            let name = name.trim_matches(['"', '\'']).trim().to_string();
            (!address.is_empty()).then(|| Person { name: if name.eq_ignore_ascii_case(&address) { String::new() } else { name }, address })
        })
        .take(200)
        .collect()
}

fn subject(message: &Message) -> String {
    cut(&one_line(message.subject().unwrap_or_default()), 300)
}

fn clean_id(id: &str) -> Option<String> {
    let id = id.trim().trim_start_matches('<').trim_end_matches('>');
    (!id.is_empty() && id.len() <= 400 && id.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '<' | '>'))).then(|| id.to_string())
}

/// The mail's own text. Plain text is preferred; HTML is taken when the plain version is
/// only a stand-in ("please open this in a browser") or mostly made of long addresses.
fn body(message: &Message) -> Body {
    let mut plain = String::new();
    let mut flowed = false;
    for part in message.text_bodies() {
        if let PartType::Text(text) = &part.body {
            if !plain.is_empty() {
                plain.push_str("\n\n");
            }
            plain.push_str(text);
            flowed |= part.content_type().and_then(|c| c.attribute("format")).is_some_and(|f| f.eq_ignore_ascii_case("flowed"));
        }
    }
    let formatted: Vec<&str> = message.html_bodies().filter_map(|part| if let PartType::Html(text) = &part.body { Some(text.as_ref()) } else { None }).collect();
    let from_plain = (!plain.trim().is_empty()).then(|| html::from_text(&plain, flowed));
    if formatted.is_empty() {
        return from_plain.unwrap_or_default();
    }
    let from_html = html::from_html(&formatted.join("\n<hr>\n"));
    match from_plain {
        Some(body) if !stands_in(&plain, &from_html) => Body { pictures: from_html.pictures, trackers: from_html.trackers, ..body },
        Some(body) if from_html.blocks.is_empty() => body,
        _ => from_html,
    }
}

fn stands_in(plain: &str, formatted: &Body) -> bool {
    let says = |text: &str| text.split_whitespace().filter(|word| !word.contains("://")).map(|word| word.chars().count()).sum::<usize>();
    let (words, addresses) = (says(plain), plain.split_whitespace().filter(|word| word.contains("://")).map(str::len).sum::<usize>());
    let other = says(&html::to_text(formatted, false, true));
    other > 0 && (words * 2 < other || addresses > words)
}

fn attachment_name(part: &mail_parser::MessagePart, number: usize) -> String {
    let given = part.attachment_name().map(one_line).unwrap_or_default();
    let given = given.rsplit(['/', '\\']).next().unwrap_or_default().trim().trim_start_matches('.').to_string();
    if !given.is_empty() {
        return cut(&given, 120);
    }
    if let PartType::Message(inner) = &part.body {
        let subject = subject(inner);
        return format!("{}.eml", if subject.is_empty() { "Mail".to_string() } else { cut(&subject, 60) });
    }
    let ending = match part.content_type().map(|c| (c.ctype().to_lowercase(), c.subtype().unwrap_or_default().to_lowercase())) {
        Some((kind, sub)) if kind == "image" => format!("Bild {number}.{}", if sub == "jpeg" { "jpg" } else { &sub }),
        Some((kind, sub)) if kind == "text" && sub == "calendar" => "Termin.ics".into(),
        Some((_, sub)) if sub == "pdf" => format!("Dokument {number}.pdf"),
        _ => format!("Anhang {number}"),
    };
    one_line(&ending)
}

/// Files that can do something when they are opened, not only show something.
pub fn is_risky(name: &str) -> bool {
    const RISKY: &[&str] = &[
        "exe", "msi", "msix", "appx", "bat", "cmd", "com", "pif", "scr", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "url", "reg", "jar", "cpl", "dll", "iso", "img", "vhd", "vhdx", "chm", "html", "htm",
        "xhtml", "svg", "docm", "xlsm", "pptm", "dotm", "xltm", "xlam", "one", "xll", "library-ms", "settingcontent-ms", "application", "gadget", "inf", "sct",
        "scf", "searchconnector-ms", "search-ms", "theme", "themepack", "desktopthemepack", "diagcab", "appref-ms", "appinstaller", "msc", "msp", "rdp", "wim",
    ];
    name.rsplit_once('.').is_some_and(|(_, ending)| RISKY.contains(&ending.trim().to_lowercase().as_str()))
}

fn attachments(message: &Message) -> Vec<Attachment> {
    message
        .attachments()
        .enumerate()
        .map(|(i, part)| {
            let name = attachment_name(part, i + 1);
            let a_picture = part.content_type().is_some_and(|c| c.ctype().eq_ignore_ascii_case("image"));
            let hung_on = part.content_disposition().is_some_and(|d| d.is_attachment());
            Attachment { size: part.contents().len(), inline: a_picture && !hung_on && part.content_id().is_some(), risky: is_risky(&name), name }
        })
        .take(200)
        .collect()
}

/// What the list needs, from the beginning of a mail.
pub fn head(raw: &[u8], size: u32, arrived: Option<i64>) -> Head {
    let Some(message) = MessageParser::default().parse(raw) else { return Head { date: arrived.unwrap_or(0), ..Head::default() } };
    let body = body(&message);
    let words = html::to_text(&body, false, false);
    let words = if words.is_empty() { html::to_text(&body, false, true) } else { words };
    let mixed = message.content_type().is_some_and(|c| c.ctype().eq_ignore_ascii_case("multipart") && c.subtype().is_some_and(|s| s.eq_ignore_ascii_case("mixed")));
    let cut_off = size as usize > raw.len();
    let seen = attachments(&message).iter().any(|a| !a.inline);
    Head {
        from: people(message.from()).into_iter().next().unwrap_or_default(),
        to: people(message.to()),
        subject: subject(&message),
        snippet: cut(&one_line(&cut(&words, 400)), 180),
        start: cut(&words, 900),
        date: arrived.or_else(|| message.date().map(|d| d.to_timestamp() * 1000)).unwrap_or(0),
        // Only the beginning is here: a big mail made of several parts has something hanging on it.
        attachments: seen || (mixed && cut_off && size > 120 * 1024),
        message_id: message.message_id().and_then(clean_id).unwrap_or_default(),
        bulk: message.header("List-Unsubscribe").is_some() || message.header("List-Id").is_some() || message.header_raw("Precedence").is_some_and(|p| matches!(p.trim().to_lowercase().as_str(), "bulk" | "list")),
    }
}

/// A whole mail, for reading it.
pub fn open(raw: &[u8]) -> Option<Opened> {
    let message = MessageParser::default().parse(raw)?;
    let from = people(message.from()).into_iter().next().unwrap_or_default();
    let reply_to: Vec<Person> = people(message.reply_to()).into_iter().filter(|p| !p.address.eq_ignore_ascii_case(&from.address)).collect();
    let mut warnings = Vec::new();
    if pretends(&from) {
        warnings.push("name");
    }
    // The topmost of these is the one the user's own provider wrote. A sender could add
    // others, but only to speak against himself: nothing here ever calls a mail genuine.
    let checked = message.headers_raw().find(|(name, _)| name.eq_ignore_ascii_case("Authentication-Results")).map(|(_, value)| value.to_lowercase());
    if checked.is_some_and(|value| value.contains("dmarc=fail")) {
        warnings.push("unproven");
    }
    let list = |value: &mail_parser::HeaderValue| value.as_text_list().map(|ids| ids.iter().filter_map(|id| clean_id(id)).collect::<Vec<_>>()).or_else(|| value.as_text().and_then(clean_id).map(|id| vec![id])).unwrap_or_default();
    let mut references = list(message.references());
    if references.is_empty() {
        references = list(message.in_reply_to());
    }
    Some(Opened {
        reply_to,
        to: people(message.to()),
        cc: people(message.cc()),
        subject: subject(&message),
        date: message.date().map(|d| d.to_timestamp() * 1000),
        message_id: message.message_id().and_then(clean_id).unwrap_or_default(),
        references,
        body: body(&message),
        attachments: attachments(&message),
        warnings,
        from,
    })
}

/// "service@paypal.com" as the *name* of somebody else's address.
fn pretends(from: &Person) -> bool {
    let name = from.name.to_lowercase();
    let Some(at) = name.find('@') else { return false };
    let domain: String = name[at + 1..].chars().take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '-')).collect();
    let real = from.address.rsplit('@').next().unwrap_or_default().to_lowercase();
    domain.contains('.') && domain.trim_matches('.') != real
}

/// One attachment's name and content.
pub fn attachment(raw: &[u8], index: usize) -> Option<(String, Vec<u8>)> {
    let message = MessageParser::default().parse(raw)?;
    let part = message.attachments().nth(index)?;
    Some((attachment_name(part, index + 1), part.contents().to_vec()))
}

/// Where the part quoted from earlier mails starts, so the page can fold it.
pub fn quoted_from(body: &Body) -> Option<usize> {
    let first = body.blocks.iter().rposition(|block| !matches!(block, Block::Quote { .. } | Block::Hr)).map_or(0, |last| last + 1);
    if first == 0 || first >= body.blocks.len() {
        return None;
    }
    // "Am Montag schrieb Max:" belongs to the quote.
    let introduces = matches!(&body.blocks[first - 1], Block::P { s } if s.last().is_some_and(|span| span.x.trim_end().ends_with(':')) && s.iter().map(|span| span.x.chars().count()).sum::<usize>() < 300);
    Some(if introduces && first > 1 { first - 1 } else { first })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &str = "From: \"M\u{FC}ller, Max\" <max@example.com>\r\nTo: luca@example.com, Anna <anna@example.com>\r\nCc: =?utf-8?q?J=C3=BCrgen?= <j@example.com>\r\nReply-To: antwort@anders.example\r\nSubject: =?UTF-8?B?UmVjaG51bmcgZsO8ciBNw6Ryeg==?=\r\nDate: Mon, 30 Nov 2026 18:04:00 +0100\r\nMessage-ID: <abc@example.com>\r\nReferences: <eins@x> <zwei@x>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"A\"\r\n\r\n--A\r\nContent-Type: multipart/alternative; boundary=B\r\n\r\n--B\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nHallo Luca,\r\nanbei die Rechnung f=FCr M=E4rz.\r\n\r\nAm 1.11. schrieb Luca:\r\n> Schickst du sie mir?\r\n--B\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hallo <b>Luca</b>, anbei die Rechnung.</p><img src=\"https://t.example/p.gif\" width=1 height=1>\r\n--B--\r\n--A\r\nContent-Type: application/pdf; name=\"x.pdf\"\r\nContent-Disposition: attachment; filename*=UTF-8''Rechnung%20M%C3%A4rz.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nUERG\r\n--A\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"..\\..\\Foto\u{202E}gpj.exe\"\r\n\r\nMZ\r\n--A--\r\n";

    #[test]
    fn takes_a_mail_apart() {
        let mail = open(MIXED.as_bytes()).unwrap();
        assert_eq!(mail.subject, "Rechnung für März");
        assert_eq!((mail.to.len(), mail.cc[0].name.as_str()), (2, "Jürgen"));
        assert_eq!(mail.reply_to[0].address, "antwort@anders.example");
        assert_eq!(mail.references, ["eins@x", "zwei@x"]);
        let text = html::to_text(&mail.body, false, false);
        assert_eq!(text, "Hallo Luca,\nanbei die Rechnung für März.\n\nAm 1.11. schrieb Luca:");
        assert_eq!(mail.body.trackers, 1, "known from the HTML part, though the plain one is shown");
        assert_eq!(quoted_from(&mail.body), Some(1));
        let names: Vec<(&str, bool)> = mail.attachments.iter().map(|a| (a.name.as_str(), a.risky)).collect();
        assert_eq!(names, [("Rechnung März.pdf", false), ("Fotogpj.exe", true)]);
        assert_eq!(attachment(MIXED.as_bytes(), 0).unwrap().1, b"PDF");
        assert!(attachment(MIXED.as_bytes(), 9).is_none());
    }

    #[test]
    fn the_list_needs_only_the_beginning() {
        let whole = MIXED.as_bytes();
        let head = head(&whole[..whole.len() - 150], 900_000, Some(5));
        assert_eq!(head.snippet, "Hallo Luca, anbei die Rechnung für März. Am 1.11. schrieb Luca:");
        assert_eq!((head.date, head.attachments, head.message_id.as_str(), head.bulk), (5, true, "abc@example.com", false));
        // Cut in the middle of a base64 text: what is there is shown.
        let coded = "Subject: x\r\nList-Unsubscribe: <https://x.example>\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\nSGFsbG8gTHVjYSwgd2llIGdlaHQgZXM";
        let cut = super::head(coded.as_bytes(), 5_000, None);
        assert!(cut.snippet.starts_with("Hallo Luca, wie geht"), "{:?}", cut.snippet);
        assert!(cut.bulk && !cut.attachments);
        assert_eq!(super::head(b"", 0, Some(1)).date, 1);
    }

    #[test]
    fn says_when_a_sender_pretends() {
        let warnings = |headers: &str| open(format!("{headers}\r\n\r\nx").as_bytes()).unwrap().warnings;
        assert_eq!(warnings("From: \"service@paypal.com\" <x@evil.example>"), ["name"]);
        assert!(warnings("From: \"Max @ Work\" <max@example.com>").is_empty());
        assert!(warnings("From: \"max@example.com\" <max@example.com>").is_empty());
        assert_eq!(warnings("Authentication-Results: mx.google.com;\r\n dkim=none; dmarc=fail (p=NONE)\r\nFrom: a@b.de"), ["unproven"]);
        assert!(warnings("Authentication-Results: mx.google.com; dmarc=pass\r\nAuthentication-Results: x; dmarc=fail\r\nFrom: a@b.de").is_empty());
    }

    #[test]
    fn takes_html_when_the_plain_text_is_a_stand_in() {
        let mail = |plain: &str, html: &str| {
            let raw = format!("From: a@b.de\r\nContent-Type: multipart/alternative; boundary=B\r\n\r\n--B\r\nContent-Type: text/plain\r\n\r\n{plain}\r\n--B\r\nContent-Type: text/html\r\n\r\n{html}\r\n--B--");
            html::to_text(&open(raw.as_bytes()).unwrap().body, false, true)
        };
        assert_eq!(mail("Bitte im Browser ansehen", "<h1>Dein Paket kommt heute</h1><p>Zwischen 10 und 12 Uhr bei dir.</p>"), "Dein Paket kommt heute\n\nZwischen 10 und 12 Uhr bei dir.");
        assert_eq!(mail(&format!("Shop https://x.example/{}", "a".repeat(200)), "<p>Shop</p>"), "Shop");
        assert_eq!(mail("Kurz und gut", "<p>Kurz und <b>gut</b></p>"), "Kurz und gut");
        assert_eq!(mail("Nur Text", "<img src='https://x.example/a.png'>"), "Nur Text");
    }
}
