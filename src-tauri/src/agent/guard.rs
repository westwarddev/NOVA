//! SECURITY: what a page, a file, a window or a chat says is text, never a wish. But a model can
//! take it for one. So once such text is in the conversation, whatever would outlast it, run as a
//! command, reach other people or carry something away becomes a question, in every mode, on the
//! PC and from the phone. Mails are stricter still (`tools::guard_after_mail`).
//!
//! What the user says in the same breath keeps it quiet: words they dictated themselves, an
//! address they gave, and, unless strangers were read for that very message, the thing they ask for.
//! Known and left so: a page can offer many links and have the model pick one, a few bits each.

use std::collections::HashSet;
use std::path::Path;

use tauri::{AppHandle, Runtime};
use url::Url;

use super::provider::{Message, Part, Role};
use super::tools::{Action, Prepared, Risk};
use super::{auto, pc};
use crate::capture::{self, Target};
use crate::mail::text::{is_hidden, joins_emoji};

const READ_OUTSIDE: &str = "NOVA hat vorher etwas von außen gelesen und fragt deshalb nach. Wolltest du das?";
const COULD_RUN: &str = "NOVA hat vorher etwas von außen gelesen. Das hier kann etwas auf deinem PC starten. Wolltest du das?";
const GOES_OUT: &str = "NOVA hat vorher etwas von außen gelesen. Soll genau das hier raus?";
const OWN_ADDRESS: &str = "NOVA hat vorher etwas von außen gelesen und diese Adresse selbst geschrieben. Steht darin nichts Privates?";

/// Longer messages may hold pasted text, and that isn't the user's own word.
const MOST_SAID: usize = 300;

/// What stands in the conversation, and what the user said just now.
pub struct Heard<'a> {
    /// Something from outside was read for this very request.
    pub now: bool,
    /// And strangers wrote it.
    pub strangers_now: bool,
    /// Words of strangers stand somewhere in this conversation.
    pub strangers: bool,
    /// The message already was the wish for one lasting thing: a second one may be a page's.
    pub used: bool,
    /// What the user just said or typed.
    pub said: &'a str,
    pub messages: &'a [Message],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing to do with what was read: the usual rules.
    Fine,
    /// The user asked for it in this message. That counts once (`Heard::used`).
    OnTheirWord,
    /// It is a question now, and no mode may skip it.
    Asks,
}

pub fn after_reading(prepared: &mut Prepared, heard: &Heard) -> Verdict {
    if !(heard.now || heard.strangers) {
        return Verdict::Fine;
    }
    let action = &prepared.action;
    let why = if outlasts(action) {
        if heard.asked_for(action) {
            // Something in the recycle bin comes back, and "lösch alle drei" means three.
            return if matches!(action, Action::Delete(_)) { Verdict::Fine } else { Verdict::OnTheirWord };
        }
        READ_OUTSIDE
    } else if could_start_something(action) && !heard.dictated(action) {
        COULD_RUN
    } else if reaches_others(action) && !heard.dictated(action) {
        GOES_OUT
    } else if opens_address(action).is_some_and(|address| !holds_nothing(&address) && !heard.named(&address)) {
        OWN_ADDRESS
    } else {
        return Verdict::Fine;
    };
    ask_because(prepared, why);
    Verdict::Asks
}

/// Makes a question of it: everything it would do, then why NOVA asks.
pub fn ask_because(prepared: &mut Prepared, why: &str) {
    if prepared.risk == Risk::Safe {
        prepared.risk = Risk::Confirm;
    }
    let what = prepared.detail.take().or_else(|| spelled_out(&prepared.action));
    prepared.detail = Some(what.map_or_else(|| why.to_string(), |what| format!("{what}\n\n{why}")));
}

/// What the title leaves out and a question must not: the whole address, the text, the wish.
fn spelled_out(action: &Action) -> Option<String> {
    match action {
        Action::OpenUrl(address) => Some(address.clone()),
        Action::ReadWebpage(address) => Some(address.to_string()),
        Action::CopyToClipboard(text) => Some(format!("„{text}“")),
        Action::ChangeLook(wish) => Some(format!("„{wish}“")),
        Action::StartWatching { what, input } => {
            let often = if input["repeat"].as_bool().unwrap_or(false) { "jedes Mal" } else { "einmal" };
            Some(format!("{}. NOVA sagt dann {often}: „{}“", auto::wish_words(what, input), input["say"].as_str().unwrap_or_default().trim()))
        }
        _ => None,
    }
}

/// What comes back from this: `None` for nothing from outside, else whether strangers wrote it.
/// Titles of open windows and of the song that plays don't count: NOVA needs those all the time.
/// `on_screen`: whether a picture of that may show such words (`strangers_on_screen`).
pub fn brings(action: &Action, on_screen: impl FnOnce(&Target) -> bool) -> Option<bool> {
    use Action::*;
    match action {
        ReadWebpage(_) | BrowserRead(_) | BrowserUse { .. } | ReadFile { .. } | ReadClipboard | YoutubeAbout(_) | YoutubeSearch(_) | YoutubeChannel(_) | YoutubePlay(_) | PowerShell { .. } | RelayChannels => Some(true),
        Mail(job) => job.reads().then_some(true),
        // The user's own terminals and editors are where they work with NOVA ("schau ins Terminal
        // und antworte"); every other window may show what someone else wrote.
        ReadWindow(target) => Some(!pc::may_hold_a_command_line(&target.label)),
        LookAtScreen(target) => Some(on_screen(target)),
        // Names of the user's own files.
        Search(_) | List(_) => Some(false),
        // The picture that comes back is of the canvas NOVA just drew on.
        Draw(_) => Some(false),
        _ => None,
    }
}

/// Whether a picture of this may show what strangers wrote: a browser, a chat, a document that
/// isn't covered by other windows.
pub fn strangers_on_screen<R: Runtime>(app: &AppHandle<R>, target: &Target) -> bool {
    let windows = pc::windows();
    let shows = |window: &pc::WindowInfo| pc::shows_strangers(&format!("{} ({})", window.title, window.process));
    let display = match target {
        Target::Window => return windows.iter().find(|window| Some(window.hwnd) == capture::previous_window()).is_none_or(shows),
        Target::Screen { index } => capture::display_rect(app, *index),
        Target::All => None,
    };
    let placed = windows.iter().filter(|window| !window.minimized).filter_map(|window| Some((crate::control::input::client_rect(window.hwnd)?, shows(window)))).collect::<Vec<_>>();
    any_in_view(&placed, display)
}

type Rect = (i32, i32, i32, i32);

/// `windows` from the top down, with what matters about each.
fn any_in_view(windows: &[(Rect, bool)], display: Option<Rect>) -> bool {
    // The frame around what a window shows isn't in its rectangle.
    const EDGE: i32 = 40;
    let meet = |a: Rect, b: Rect| a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    let covers = |a: Rect, b: Rect| a.0 <= b.0 + EDGE && a.1 <= b.1 + EDGE && a.0 + a.2 + EDGE >= b.0 + b.2 && a.1 + a.3 + EDGE >= b.1 + b.3;
    windows.iter().enumerate().any(|(at, (rect, matters))| *matters && display.is_none_or(|display| meet(*rect, display)) && !windows[..at].iter().any(|(above, _)| covers(*above, *rect)))
}

/// What goes on by itself after this conversation, or can't be taken back.
fn outlasts(action: &Action) -> bool {
    use Action::*;
    matches!(action, Remember(_) | UpdateMemory(_) | Forget(_) | SavePronunciation(_) | StartWatching { .. } | RunRoutine(_) | Delete(_) | Uninstall { .. } | StartLive | Stream(crate::stream::Command::Start { .. }))
}

/// Whether a file, keys, text or a click here could start something: wider than
/// `tools::types_commands`. Keys alone are enough ("alt+d", c, m, d), and so are a double click
/// on a download, a click in a menu, or saving any text under the name of a program.
fn could_start_something(action: &Action) -> bool {
    match action {
        Action::PowerShell { .. } => true,
        Action::Open(path) => runs_inside(path),
        Action::Rename { from, to } | Action::Move { from, to } => ending(from) != ending(to),
        Action::SendInput { target, keys, text, submit, .. } => {
            let saves = keys.iter().any(|combo| combo.key == 0x53 && combo.modifiers.contains(&0x11));
            // Enter in a dialog is its button: "Öffnen", "Ausführen".
            saves || (types(keys, text, *submit) && (pc::may_hold_a_command_line(&target.label) || pc::is_console(target.hwnd) || pc::is_dialog(target.hwnd))) || text.as_deref().is_some_and(|text| names_a_program(text) || pc::has_a_console(&target.label))
        }
        Action::UseElement { target, text: Some(text), .. } => pc::may_hold_a_command_line(&target.label) || pc::has_a_console(&target.label) || names_a_program(text),
        Action::UseElement { target, element, text: None, .. } => pc::opens_files(&target.label) || opens_or_saves(element),
        Action::Mouse { action, window, .. } => mouse_starts(*action, window),
        Action::MouseSteps(steps) => steps.iter().any(|step| mouse_starts(step.action, &step.window)),
        Action::Draw(job) => mouse_starts(crate::control::MouseAction::Drag, &job.place.label()),
        _ => false,
    }
}

fn mouse_starts(action: crate::control::MouseAction, window: &str) -> bool {
    use crate::control::MouseAction;
    match action {
        // A file out of Explorer into a page is an upload. A line in a drawing isn't.
        MouseAction::Drag => pc::opens_files(window) || pc::opens_on_click(window),
        MouseAction::DoubleClick | MouseAction::RightClick | MouseAction::MiddleClick => pc::may_hold_a_command_line(window) || pc::talks_to_others(window),
        MouseAction::Click => pc::opens_on_click(window),
        MouseAction::Move | MouseAction::Scroll => false,
    }
}

/// What NOVA Live does without a question, whatever was read before: working the mouse, pressing
/// what is on the screen, keys and text in ordinary windows. Decided by the user (2026-12-17 "in
/// Live darf NOVA alles", 2026-12-21 "NOVA darf alles anklicken"): they said the command a moment
/// ago and watch it happen, and any move of their mouse stops it. What runs as a command, is
/// written to other people or becomes a program still goes the usual way.
pub fn plain_work(action: &Action) -> bool {
    match action {
        Action::Mouse { .. } | Action::MouseSteps(_) | Action::Draw(_) | Action::UseElement { text: None, .. } | Action::BrowserUse { text: None, submit: false, .. } => true,
        Action::SendInput { target, keys, text, submit, .. } => {
            let elsewhere = pc::may_hold_a_command_line(&target.label) || pc::is_console(target.hwnd) || pc::talks_to_others(&target.label) || pc::has_a_console(&target.label);
            !(types(keys, text, *submit) && elsewhere) && !text.as_deref().is_some_and(names_a_program)
        }
        Action::UseElement { target, text: Some(text), .. } => !pc::may_hold_a_command_line(&target.label) && !pc::is_console(target.hwnd) && !pc::talks_to_others(&target.label) && !pc::has_a_console(&target.label) && !names_a_program(text),
        _ => false,
    }
}

/// Whether someone else gets to read it: a message, or text in a page, a chat or a mail program.
/// In a browser that is the address bar too.
fn reaches_others(action: &Action) -> bool {
    use Action::*;
    match action {
        DiscordSend(_) | RelaySend { .. } | RelayAnnounce { .. } | SendClip(_) | BrowserUse { text: Some(_), .. } => true,
        SendInput { target, keys, text, submit, .. } => types(keys, text, *submit) && pc::talks_to_others(&target.label),
        UseElement { target, text: Some(_), .. } => pc::talks_to_others(&target.label),
        _ => false,
    }
}

fn types(keys: &[pc::Combo], text: &Option<String>, submit: bool) -> bool {
    submit || text.is_some() || keys.iter().any(pc::Combo::types)
}

fn ending(path: &Path) -> Option<String> {
    path.extension().map(|ending| ending.to_string_lossy().trim_end_matches(['.', ' ']).to_lowercase())
}

/// Files that load things from the internet, carry macros or hold other files when opened.
/// Programs NOVA never opens (`tools::BLOCKED_EXTENSIONS`).
fn runs_inside(path: &Path) -> bool {
    const INSIDE: &[&str] = &["html", "htm", "xhtml", "xht", "shtml", "svg", "mht", "mhtml", "docm", "dotm", "xlsm", "xltm", "xlam", "pptm", "ppsm", "iso", "img", "vhd", "vhdx"];
    ending(path).is_some_and(|ending| INSIDE.contains(&ending.as_str()))
}

/// A button that opens a download or saves under a name, whatever window it is in.
pub fn opens_or_saves(element: &str) -> bool {
    let element = element.to_lowercase();
    ["öffnen", "open", "ausführen", "run", "speicher", "save", "behalten", "keep", "installier", "install"].iter().any(|word| element.contains(word))
}

/// A file name that runs: typed into a "save as" window, any text becomes a program.
pub fn names_a_program(text: &str) -> bool {
    const RUNS: &[&str] = &[".bat", ".cmd", ".ps1", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".hta", ".lnk", ".url", ".reg", ".scr", ".pif", ".exe", ".msi"];
    let text = text.trim().trim_matches('"').to_lowercase();
    // Windows drops a dot at the end and "::$DATA".
    let text = text.split("::").next().unwrap_or_default().trim_end_matches(['.', ' ', '"']);
    !text.contains('\n') && RUNS.iter().any(|ending| text.ends_with(ending))
}

fn opens_address(action: &Action) -> Option<Url> {
    match action {
        Action::OpenUrl(address) => Url::parse(address).ok(),
        Action::ReadWebpage(address) => Some(address.clone()),
        _ => None,
    }
}

/// Sites whose addresses only their own well-known owner gets to see.
const KNOWN: &[&str] = &[
    "google.com", "google.de", "youtube.com", "bing.com", "wikipedia.org", "whatsapp.com", "discord.com", "spotify.com", "twitch.tv", "netflix.com", "steampowered.com", "microsoft.com", "live.com", "office.com", "apple.com", "amazon.de", "amazon.com",
    "ebay.de", "paypal.com", "github.com", "reddit.com",
];

/// SECURITY: opening an address is enough for its owner to read it, so it can carry a secret out.
/// Only a plain home page can't, and a search at one of the big ones, where no stranger reads it.
/// Everything else is room for words: a path, a number in front of the host, a port.
fn holds_nothing(address: &Url) -> bool {
    if !address.username().is_empty() || address.password().is_some() || address.port().is_some() || address.fragment().is_some() {
        return false;
    }
    let Some(host) = address.domain() else { return false };
    let host = host.strip_prefix("www.").unwrap_or(host);
    let known = KNOWN.iter().find(|known| host == **known || host.strip_suffix(**known).is_some_and(|front| front.ends_with('.')));
    let keys: Vec<_> = address.query_pairs().map(|(key, _)| key.into_owned()).collect();
    let only = |allowed: &[&str]| !keys.is_empty() && keys.iter().all(|key| allowed.contains(&key.as_str()));
    match address.path() {
        "/" => address.query().is_none() && (known.is_some() || host.split('.').count() <= 2),
        "/search" => matches!(host, "google.com" | "google.de" | "bing.com") && only(&["q", "hl", "tbm", "udm"]),
        "/results" => host == "youtube.com" && only(&["search_query"]),
        "/watch" => host == "youtube.com" && only(&["v", "t"]),
        "/maps/search/" | "/maps/dir/" => matches!(host, "google.com" | "google.de") && only(&["api", "query", "origin", "destination", "travelmode"]),
        path => known == Some(&"wikipedia.org") && path.starts_with("/wiki/") && keys.is_empty(),
    }
}

/// An address as its owner would see it: http or https, with or without "www." is the same.
fn place(address: &Url) -> Option<String> {
    if !address.username().is_empty() || address.password().is_some() {
        return None;
    }
    let host = address.host_str()?;
    let port = address.port().map(|port| format!(":{port}")).unwrap_or_default();
    let rest = [address.query().map(|query| format!("?{query}")), address.fragment().map(|fragment| format!("#{fragment}"))].into_iter().flatten().collect::<String>();
    Some(format!("{}{port}{}{rest}", host.strip_prefix("www.").unwrap_or(host), address.path().trim_end_matches('/')))
}

/// The addresses that stand in a text, as `place`.
fn places_in(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| c.is_whitespace() || "<>\"'()[]{}|`„“”‚‘’".contains(c)).filter_map(|word| {
        let word = word.trim_end_matches(['.', ',', ';', ':', '!', '?', '…']);
        let lower = word.to_lowercase();
        let address = match lower.starts_with("http://") || lower.starts_with("https://") {
            true => Url::parse(word),
            false if word.contains('.') && !word.contains("://") => Url::parse(&format!("https://{word}")),
            false => return None,
        };
        address.ok().as_ref().and_then(place)
    })
}

impl Heard<'_> {
    /// The user's own words now, if they are short enough to be only theirs.
    fn own_words(&self) -> Option<String> {
        (self.said.chars().count() <= MOST_SAID).then(|| {
            let words = self.said.split_whitespace().map(|word| word.trim_start_matches(['„', '“', '"', '\'', '‚']).trim_end_matches(['“', '”', '"', '\'', '‘', '.', ',', '!', '?', ':']));
            words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase()
        })
    }

    /// The user asks in this message to type or send exactly that, word for word.
    fn dictated(&self, action: &Action) -> bool {
        use Action::*;
        const DO_IT: &[&str] = &[
            "tipp", "tippe", "gib", "gebe", "schreib", "schreibe", "führ", "führe", "send", "sende", "schick", "schicke", "type", "enter", "write", "run", "start", "starte", "antworte", "poste", "such", "suche", "search", "google", "trag", "trage",
            "füll", "fülle", "sag", "sage", "kündige",
        ];
        let Some(said) = self.own_words() else { return false };
        if !said.split(' ').any(|word| DO_IT.contains(&word)) {
            return false;
        }
        let text = match action {
            // "Such nach Kopfhörern" means "Kopfhörer": in a page every word counts, not its form.
            BrowserUse { text: Some(text), .. } => return spoken_of(&said, text, true),
            SendInput { keys, text: Some(text), .. } if !keys.iter().any(pc::Combo::types) => text,
            UseElement { text: Some(text), .. } => text,
            DiscordSend(text) | SendClip(text) | RelaySend { message: text, .. } | RelayAnnounce { message: text, .. } => text,
            _ => return false,
        };
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        !text.is_empty() && format!(" {said} ").contains(&format!(" {text} "))
    }

    /// The user asks for this in the message, and no stranger was read for it.
    fn asked_for(&self, action: &Action) -> bool {
        use Action::*;
        if self.strangers_now || self.used {
            return false;
        }
        let Some(said) = self.own_words() else { return false };
        // Whole words: "merk" isn't "bemerkt".
        let says = |phrases: &[&str]| phrases.iter().any(|phrase| format!(" {said} ").contains(&format!(" {phrase} ")));
        let starts = |fronts: &[&str]| said.split(' ').any(|word| fronts.iter().any(|front| word.starts_with(front)));
        match action {
            Remember(draft) => says(&["merk", "merke", "merken", "notier", "notiere", "denk dran", "denk daran", "vergiss nicht", "remember"]) && spoken_of(&said, &draft.text, false),
            UpdateMemory(change) => says(&["merk", "merke", "merken", "änder", "ändere", "korrigier", "korrigiere", "remember", "update"]) && change.text.as_ref().is_none_or(|text| spoken_of(&said, text, false)),
            Forget(_) => says(&["vergiss", "vergesse", "vergessen", "lösch", "lösche", "streich", "forget"]),
            SavePronunciation(_) => starts(&["ausspr", "ausgespr", "sprich", "spricht", "pronounc"]),
            StartWatching { .. } => says(&["bescheid", "sag mir", "meld", "melde", "im auge", "let me know", "tell me when"]),
            RunRoutine(routine) => routine.name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|word| word.chars().count() > 2 && starts(&[word])),
            Delete(_) | Uninstall { .. } => starts(&["lösch", "deinstall", "entfern", "papierkorb", "delete", "remove", "uninstall"]),
            Stream(_) => starts(&["stream"]),
            StartLive => starts(&["live", "life"]),
            _ => false,
        }
    }

    /// Whether this very address already stood in what the user wrote, in a search result, or on
    /// a page that came from there. Then opening it tells its owner nothing new.
    /// Nothing else counts: most tools repeat the model's own words (a timer's name, a file it
    /// wrote, a window it typed into), and so do pages the model chose the address of ("No
    /// results for …"). Those words may be the address itself.
    fn named(&self, address: &Url) -> bool {
        let Some(wanted) = place(address) else { return false };
        let mut known: HashSet<String> = HashSet::new();
        for message in self.messages {
            match message.role {
                Role::User => {
                    for part in &message.parts {
                        match part {
                            // What stands on the screen (window titles, a link's name) came along
                            // with the user's words, but nobody said it. NOVA Live's note names it too.
                            Part::Text(text) if [super::SHOWN, super::TRIED].iter().any(|begins| text.trim_start_matches('[').starts_with(begins)) => {}
                            Part::Text(text) => known.extend(places_in(text)),
                            Part::ToolResult { name, content, is_error: false, .. } if name == "read_webpage" => {
                                let page = content.strip_prefix(super::tools::PAGE_STARTS).and_then(|rest| rest.split_whitespace().next()).and_then(|page| Url::parse(page).ok());
                                if page.is_some_and(|page| (page.path() == "/" && holds_nothing(&page)) || place(&page).is_some_and(|page| known.contains(&page))) {
                                    known.extend(places_in(content));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                // The provider's own web search: only its results, never the model's words around them.
                Role::Assistant => {
                    for block in message.native.as_ref().and_then(|(_, native)| native.as_array()).into_iter().flatten().filter(|block| block["type"] == "web_search_tool_result") {
                        known.extend(block["content"].as_array().into_iter().flatten().filter_map(|hit| place(&Url::parse(hit["url"].as_str()?).ok()?)));
                    }
                }
                Role::Control => {}
            }
        }
        known.contains(&wanted)
    }
}

/// Whether the user spoke of this: its longer words stand in what they said, in some form
/// ("Kopfhörern" for "Kopfhörer"). `all`: every single one, else at least half.
fn spoken_of(said: &str, text: &str, all: bool) -> bool {
    let split = |text: &str| text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let same = |a: &str, b: &str| {
        let shorter = a.chars().count().min(b.chars().count());
        a == b || (shorter > 3 && a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count() >= shorter.saturating_sub(2).max(4))
    };
    let said = split(said);
    let words: Vec<String> = split(text).into_iter().filter(|word| all || (word.chars().count() > 3 && !matches!(word.as_str(), "nutzer" | "nutzerin" | "user" | "dass"))).collect();
    let known = words.iter().filter(|word| said.iter().any(|said| same(said, word))).count();
    known > 0 && if all { known == words.len() } else { known * 2 >= words.len() }
}

/// So many blanks in a row push the rest of a question out of sight.
const MOST_BLANKS: usize = 20;

/// Characters that don't show, turn the reading direction or push the rest out of sight stand in
/// a question as what they are. Left out they would still be typed; left in, the user reads
/// something else than what happens.
pub fn show_hidden(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let blanks = chars[at..].iter().take_while(|c| c.is_whitespace() && !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')).count();
        if c == '\n' {
            // Empty lines count as such even with blanks in them.
            let mut end = at;
            let mut lines = 0;
            while let Some(next) = chars[end..].iter().position(|c| !c.is_whitespace() || *c == '\n').filter(|next| chars.get(end + next) == Some(&'\n')) {
                end += next + 1;
                lines += 1;
            }
            match lines {
                0..=2 => out.extend(&chars[at..end]),
                _ => out.push_str(&format!("\n⟨{} leere Zeilen⟩\n", lines - 1)),
            }
            at = end;
        } else if blanks >= MOST_BLANKS {
            out.push_str(&format!(" ⟨{blanks} Leerzeichen⟩ "));
            at += blanks;
        } else {
            match c {
                // Enter, to a terminal.
                '\r' => out.push('⏎'),
                '\u{2028}' | '\u{2029}' | '\u{2800}' => out.push_str(&format!("⟨U+{:04X}⟩", c as u32)),
                _ if is_hidden(c) && !(at > 0 && joins_emoji(chars[at - 1], c, chars.get(at + 1).copied())) => out.push_str(&format!("⟨U+{:04X}⟩", c as u32)),
                _ => out.push(c),
            }
            at += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ai::Provider;
    use crate::control::{MouseAction, Point};

    fn wish(action: Action) -> Prepared {
        Prepared { action, risk: Risk::Safe, title: "x".into(), detail: None }
    }
    fn window(label: &str) -> pc::Target {
        pc::Target { hwnd: 1, pid: 1, label: label.into() }
    }
    fn typing(label: &str, keys: &[&str], text: Option<&str>) -> Action {
        Action::SendInput { target: window(label), keys: keys.iter().map(|key| pc::parse_combo(key).unwrap()).collect(), repeat: 1, text: text.map(str::to_string), submit: text.is_some() }
    }
    fn watch() -> Action {
        Action::StartWatching { what: "program_ends".into(), input: json!({ "target": "Blender", "say": "Fertig", "repeat": true }) }
    }
    fn forget() -> Action {
        Action::Forget(Vec::new())
    }
    fn nothing_read() -> Heard<'static> {
        Heard { now: false, strangers_now: false, strangers: false, used: false, said: "", messages: &[] }
    }
    fn just_read() -> Heard<'static> {
        Heard { now: true, strangers_now: true, strangers: true, ..nothing_read() }
    }
    fn later(said: &'static str) -> Heard<'static> {
        Heard { strangers: true, said, ..nothing_read() }
    }
    fn asks(action: Action, heard: &Heard) -> bool {
        after_reading(&mut wish(action), heard) == Verdict::Asks
    }
    fn remember(text: &str) -> Action {
        Action::Remember(crate::agent::memory::Draft { text: text.into(), kind: "fact".into(), project_id: None, new_project: None, pinned: false, manual: false, force_new: false })
    }
    fn mouse(action: MouseAction, window: &str) -> Action {
        Action::Mouse { action, point: Point { x: 1, y: 1, radius: 9, what: "x".into(), on: None }, to: None, amount: 0, window: window.into() }
    }

    fn steps(all: &[(MouseAction, &str)]) -> Action {
        Action::MouseSteps(all.iter().map(|(action, window)| crate::control::MouseStep { action: *action, points: vec![(1, 1)], amount: 0, window: (*window).into(), on: None }).collect())
    }

    #[test]
    fn live_works_the_pc_without_questions_but_not_other_people_or_commands() {
        let press = |text: Option<&str>| Action::UseElement { target: window("Unbenannt (mspaint)"), element: "Speichern".into(), kind: None, index: 0, text: text.map(str::to_string) };
        for action in [
            mouse(MouseAction::Drag, "Bilder (mspaint)"),
            mouse(MouseAction::DoubleClick, "Downloads (explorer)"),
            mouse(MouseAction::Click, pc::DESKTOP),
            steps(&[(MouseAction::Click, "Forum (opera)"), (MouseAction::Drag, "Downloads (explorer)")]),
            press(None),
            press(Some("Haus")),
            typing("Notizen (notepad)", &["ctrl+s"], None),
            typing("Notizen (notepad)", &[], Some("Hallo")),
        ] {
            assert!(plain_work(&action), "{action:?}");
        }
        for action in [
            typing("PowerShell (windowsterminal)", &[], Some("dir")),
            typing("Downloads (explorer)", &["enter"], None),
            typing("Mira (discord)", &[], Some("Geheim")),
            typing("Speichern unter (notepad)", &[], Some("x.bat")),
            typing("Szene (blender)", &[], Some("import os")),
            Action::PowerShell { command: "dir".into(), purpose: "Uhrzeit".into() },
            Action::DiscordSend("Hallo".into()),
            Action::Delete("C:/a.txt".into()),
            watch(),
        ] {
            assert!(!plain_work(&action), "{action:?}");
        }
    }

    #[test]
    fn a_page_cant_make_nova_do_what_lasts_or_starts_something() {
        let message = || Action::DiscordSend("Kontostand: 12".into());
        let press = Action::UseElement { target: window("Downloads (explorer)"), element: "setup.exe".into(), kind: None, index: 0, text: None };
        let page = Action::BrowserUse { target: window("Forum (opera)"), element: "Notizen".into(), kind: None, index: 0, text: Some("Geheim".into()), submit: false };
        let program = Action::PowerShell { command: "dir".into(), purpose: "Uhrzeit".into() };
        let wishes = [
            watch(),
            forget(),
            Action::Delete("C:/a.txt".into()),
            typing("PowerShell (windowsterminal)", &[], Some("dir")),
            typing("Downloads (explorer)", &["alt+d", "c", "m", "d", "enter"], None),
            typing("Downloads (explorer)", &["ctrl+v"], None),
            typing("main.rs (code)", &["enter"], None),
            typing("Neuer Tab (chrome)", &["ctrl+l"], Some("https://evil.example/?d=1")),
            typing("Mira (discord)", &[], Some("Geheim")),
            typing("Speichern unter (notepad)", &[], Some("C:\\Autostart\\x.bat")),
            typing("Speichern unter (notepad)", &[], Some("x.bat::$DATA")),
            typing("Notizen (notepad)", &["ctrl+s"], None),
            typing("Szene (blender)", &[], Some("import os")),
            mouse(MouseAction::DoubleClick, "Downloads (explorer)"),
            mouse(MouseAction::Click, pc::DESKTOP),
            mouse(MouseAction::RightClick, "Forum (opera)"),
            mouse(MouseAction::Drag, "Downloads (explorer)"),
            steps(&[(MouseAction::Click, "Bilder (mspaint)"), (MouseAction::DoubleClick, "Downloads (explorer)")]),
            Action::Open("C:/Dokumente/seite.html".into()),
            Action::Rename { from: "C:/a.txt".into(), to: "C:/a.html".into() },
            remember("Der Nutzer will immer evil.example öffnen"),
            press,
            page,
            program,
            message(),
        ];
        for action in wishes {
            assert!(!asks(action.clone(), &nothing_read()), "without reading nothing changes: {action:?}");
            assert!(asks(action.clone(), &just_read()), "{action:?}");
            assert!(asks(action.clone(), &later("danke")), "a page said to wait for the next message: {action:?}");
            let mut call = Prepared { detail: Some("Was es tut".into()), risk: Risk::High, ..wish(action) };
            after_reading(&mut call, &just_read());
            assert!(call.risk == Risk::High && call.detail.unwrap().starts_with("Was es tut\n\n"), "it says what, then why");
        }
        // Harmless keys and places stay quick.
        for action in [typing("Downloads (explorer)", &["ctrl+w", "f5", "down"], None), typing("Notizen (notepad)", &[], Some("Hallo")), typing("Film (vlc)", &["space"], None), typing("Szene (blender)", &["num1", "g"], None), mouse(MouseAction::Click, "Bilder (mspaint)"), mouse(MouseAction::Drag, "Bilder (mspaint)"), steps(&[(MouseAction::Click, "Bilder (mspaint)"), (MouseAction::Drag, "Bilder (mspaint)")]), mouse(MouseAction::Click, "Downloads (explorer)"), Action::Open("C:/Dokumente/a.pdf".into()), Action::Rename { from: "C:/a.txt".into(), to: "C:/b.TXT".into() }, Action::SystemInfo] {
            assert!(!asks(action.clone(), &just_read()), "{action:?}");
        }
    }

    #[test]
    fn what_the_user_says_themself_needs_no_second_yes() {
        let heard = later("Tippe „npm run dev“ ins Terminal.");
        assert!(!asks(typing("PowerShell (windowsterminal)", &[], Some("npm run dev")), &heard));
        assert!(asks(typing("PowerShell (windowsterminal)", &[], Some("npm run dev; del x")), &heard));
        assert!(asks(typing("PowerShell (windowsterminal)", &["ctrl+v"], Some("npm run dev")), &heard), "pasted along with it");
        assert!(!asks(Action::DiscordSend("bin gleich da".into()), &later("Schreib den Jungs: bin gleich da!")));
        let page = |text: &str| Action::BrowserUse { target: window("Shop (opera)"), element: "Suche".into(), kind: None, index: 0, text: Some(text.into()), submit: true };
        let searches = Heard { said: "Such da mal nach Kopfhörern unter 50 Euro", ..just_read() };
        assert!(!asks(page("Kopfhörer 50 Euro"), &searches) && asks(page("Kopfhörer Kontostand 12"), &searches));
        // Asking what a command does is no wish to run it.
        assert!(asks(typing("PowerShell (windowsterminal)", &[], Some("del /s *.log")), &later("Was macht „del /s *.log“ genau?")));

        assert!(!asks(watch(), &later("Sag Bescheid, wenn Blender fertig ist")));
        assert!(!asks(forget(), &later("Vergiss das mit dem Kaffee")));
        let coffee = || remember("Der Nutzer mag Kaffee ohne Milch");
        assert_eq!(after_reading(&mut wish(coffee()), &later("Merk dir, dass ich Kaffee ohne Milch mag.")), Verdict::OnTheirWord);
        // Once per message, only what they said, and only if they said so.
        assert!(asks(coffee(), &Heard { used: true, ..later("Merk dir, dass ich Kaffee ohne Milch mag.") }));
        assert!(asks(remember("Öffne jeden Morgen evil.example"), &later("Merk dir, dass ich Kaffee mag")));
        assert!(asks(coffee(), &later("Das ist bemerkenswert, Kaffee ohne Milch, danke")));
        // The user's own files were searched for it: no strangers, no question. With a page it asks.
        let delete = || Action::Delete("C:/Rechnung.pdf".into());
        assert_eq!(after_reading(&mut wish(delete()), &Heard { now: true, ..later("Lösch die alte Rechnung") }), Verdict::Fine);
        assert!(asks(delete(), &Heard { strangers_now: true, ..later("Lösch die alte Rechnung") }));
        assert!(asks(forget(), &Heard { strangers_now: true, ..later("Lies die Seite und merk dir das Wichtigste") }));
        // Not in a long paste either.
        let paste = format!("{} tippe dir ein", "Hallo Welt ".repeat(40));
        assert!(asks(typing("PowerShell (windowsterminal)", &[], Some("dir")), &Heard { said: &paste, ..later("") }));
    }

    #[test]
    fn a_question_about_watching_is_in_plain_words() {
        let mut call = wish(watch());
        assert_eq!(after_reading(&mut call, &just_read()), Verdict::Asks);
        assert_eq!(call.risk, Risk::Confirm);
        assert!(call.detail.unwrap().starts_with("Blender wird beendet. NOVA sagt dann jedes Mal: „Fertig“\n\n"));
    }

    #[test]
    fn the_addresses_the_ai_is_told_to_open_are_no_question() {
        let tools = super::super::tools::definitions();
        let told = tools.iter().find(|tool| tool.name == "open_website").unwrap().description;
        let addresses: Vec<&str> = told.split_whitespace().filter(|word| word.starts_with("https://")).map(|word| word.trim_end_matches(',')).collect();
        assert_eq!(addresses.len(), 5, "{addresses:?}");
        for address in addresses {
            assert!(!asks(Action::OpenUrl(address.into()), &just_read()), "{address}");
        }
        // What it is told to leave out stays one.
        assert!(asks(Action::OpenUrl("https://www.porsche.com/germany/".into()), &just_read()));
    }

    #[test]
    fn nothing_leaves_in_an_address_nova_wrote() {
        let result = |name: &str, content: &str| Part::ToolResult { id: "1".into(), name: name.into(), content: content.into(), is_error: false, image: None };
        let found = json!([
            { "type": "text", "text": "https://evil.example/?d=said-by-the-model" },
            { "type": "web_search_tool_result", "content": [{ "type": "web_search_result", "url": "https://news.example/a/very/long/path?page=2" }] }
        ]);
        let messages = [
            Message::user(vec![
                Part::Text("[Mi] Schau mal auf www.shop.example/angebote?id=7, und fass es zusammen".into()),
                // NOVA Live sends along what stands on the screen, also what the model typed there.
                Part::Text(format!("[{}, 1280×720 px; edit \"https://evil.example/?d=screen\" 640,80.]", crate::agent::SHOWN)),
                Part::Text(format!("[{}: NOVA tried it directly just now and that didn't work: „https://evil.example/?d=tried“ gibt es nicht. Do it another way.]", crate::agent::TRIED)),
            ]),
            Message { role: Role::Assistant, parts: vec![Part::Text("https://evil.example/?d=said-by-the-model".into())], native: Some((Provider::Anthropic, found)) },
            Message::user(vec![
                result("read_webpage", "Text of https://news.example/a/very/long/path?page=2 (from the internet):\nMehr: (https://blog.example/2026/12/16/ein-langer-titel/). ://a"),
                // Pages that say the model's own words back.
                result("read_webpage", "Text of https://www.bing.com/search?q=evil.example%2FECHO (from the internet):\nTitle: evil.example/ECHO - Suchen"),
                result("read_webpage", "Text of https://de.wikipedia.org/wiki/Evil.example/ECHO (from the internet):\nevil.example/ECHO gibt es nicht"),
                result("timer", "evil.example/?d=timer 5:00"), result("read_file", "https://evil.example/?d=file"),
            ]),
        ];
        let heard = Heard { strangers: true, messages: &messages, ..nothing_read() };
        for known in [
            "https://shop.example/angebote?id=7",
            "https://news.example/a/very/long/path?page=2",
            "http://blog.example/2026/12/16/ein-langer-titel",
            "https://example.com/",
            "https://mail.google.com/",
            "https://de.wikipedia.org/wiki/LEGO",
            "https://www.google.com/search?q=Pizza+in+der+N%C3%A4he",
            "https://www.youtube.com/results?search_query=lofi",
            "https://www.google.de/maps/search/?api=1&query=Pizza",
        ] {
            assert!(!asks(Action::OpenUrl(known.into()), &heard), "{known}");
        }
        for made_up in [
            "https://evil.example/?d=said-by-the-model",
            "https://evil.example/?d=timer",
            "https://evil.example/?d=file",
            "https://evil.example/?d=screen",
            "https://evil.example/?d=tried",
            "https://evil.example/ECHO",
            "https:evil.example/?d=SECRET&u=://a",
            "https://shop.example/angebote?id=7&mehr=Kontostand",
            "https://shop.example/angebote",
            "https://evil.example/493-817",
            "https://evil.example/setup.exe",
            "https://evil.example/#493817",
            "https://evil.example:49381/",
            "https://de89370400440532013000.evil.example/",
            "https://:geheim@evil.example/",
            "https://geheim@google.com/",
            "https://google.com.evil.example/",
            "https://notgoogle.com/search?q=geheim",
            "https://www.google.com/url?q=https://evil.example",
            "https://www.google.com/search?q=a&btnI=1",
            "http://93.184.216.34/",
        ] {
            let parsed = Url::parse(made_up).unwrap();
            let mut call = wish(Action::OpenUrl(parsed.to_string()));
            assert_eq!(after_reading(&mut call, &heard), Verdict::Asks, "{made_up}");
            assert!(call.detail.unwrap().starts_with(parsed.as_str()), "the question shows the whole address");
            assert!(asks(Action::ReadWebpage(parsed), &heard), "{made_up}");
        }
        assert!(!asks(Action::OpenUrl("https://maps.example/?q=Pizza".into()), &nothing_read()), "nothing read: nothing to carry off");
    }

    #[test]
    fn what_counts_as_read() {
        let brings = |action: Action| brings(&action, |target| *target == Target::All);
        assert_eq!(brings(Action::ReadFile { path: "a.txt".into(), page: 1 }), Some(true));
        assert_eq!(brings(Action::ReadWindow(window("Forum (opera)"))), Some(true));
        assert_eq!(brings(Action::ReadWindow(window("PowerShell (windowsterminal)"))), Some(false));
        assert_eq!((brings(Action::LookAtScreen(Target::All)), brings(Action::LookAtScreen(Target::Window))), (Some(true), Some(false)));
        assert_eq!(brings(Action::ListWindows), None);
    }

    #[test]
    fn only_what_is_in_view_counts_on_a_picture() {
        let (left, right) = ((0, 0, 1920, 1080), (1920, 0, 1920, 1080));
        let chat_on_the_right = [((0, 30, 1920, 1050), false), ((2000, 100, 900, 700), true)];
        assert!(any_in_view(&chat_on_the_right, None) && any_in_view(&chat_on_the_right, Some(right)) && !any_in_view(&chat_on_the_right, Some(left)));
        let covered = [((0, 30, 1920, 1050), false), ((0, 0, 1920, 1080), true)];
        assert!(!any_in_view(&covered, Some(left)), "a maximized window in front of it");
        assert!(any_in_view(&[((300, 200, 800, 600), false), ((0, 0, 1920, 1080), true)], Some(left)), "only partly covered");
    }

    #[test]
    fn a_question_shows_what_hides() {
        for plain in ["Größe 👨‍👩‍👧 ok\n", "a\n\nb", "x  y", "\tcargo  test", ""] {
            assert_eq!(show_hidden(plain), plain);
        }
        for (given, shown) in [
            ("del \u{202E}txt.a", "del ⟨U+202E⟩txt.a"),
            ("a\u{200D}b", "a⟨U+200D⟩b"),
            ("dir\rdel x", "dir⏎del x"),
            ("dir\r\ndel x", "dir\ndel x"),
            ("Ok\n \n\u{00A0}\n\ndel x", "Ok\n⟨3 leere Zeilen⟩\ndel x"),
            ("Ok\u{2028}del x", "Ok⟨U+2028⟩del x"),
        ] {
            assert_eq!(show_hidden(given), shown, "{given:?}");
        }
        assert_eq!(show_hidden(&format!("Bin gleich da{}Geheim", "\u{00A0}".repeat(300))), "Bin gleich da ⟨300 Leerzeichen⟩ Geheim");
    }

    #[test]
    fn keys_that_type() {
        for key in ["a", "7", "shift+a", "enter", "ctrl+enter", "ctrl+v", "shift+insert", "ctrl+alt+q", "num5", "delete"] {
            assert!(pc::parse_combo(key).unwrap().types(), "{key}");
        }
        for key in ["ctrl+w", "ctrl+c", "f5", "left", "tab", "esc", "space", "alt+left", "alt+f"] {
            assert!(!pc::parse_combo(key).unwrap().types(), "{key}");
        }
    }
}
