//! The dock's Claude widget: what Claude Code used, read from its own session logs; and the
//! "apps" widgets' links into other apps (app links, at the bottom): a WhatsApp chat, a Discord
//! channel, any Start-menu app by its name.
//!
//! Claude Code writes every conversation to `.claude\projects\<project>\*.jsonl` in the user's
//! folder (its subagents one level deeper), one JSON object per line; every answer of the model
//! carries its `message.usage`. The files get huge (hundreds of MB) and one is being written
//! while it is read, so each is read once and after that only what was added: its byte offset is
//! remembered, and a last line without its newline waits for the next time. An answer is written
//! once per content block (the same message id and request id): it counts once. Kept are only
//! numbers, the model, the time and the name of the project's folder, never what was said, and
//! only for eight days, in memory.
//!
//! Nothing here touches Claude Code's credentials: only `*.jsonl` files under `projects`.
//!
//! The 5-hour windows follow Claude's limits as far as they can be seen from outside (the way
//! ccusage counts them): a window starts at the full hour of the first message after the last
//! window ended and lasts five hours. The real limits only Claude knows (`/usage`): Claude Code
//! keeps no percentages on disk (checked 2026-12-14), it only hands them to a status line script.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::apps::AppCatalog;
use crate::storage::Database;

type CommandResult<T> = Result<T, String>;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Claude's usage window.
pub const WINDOW: i64 = 5 * HOUR;
/// What is kept: a week and a day (the week's chart, and the windows that lead into today).
const KEEP: i64 = 8 * DAY;
/// The burn rate: tokens per minute over this last span.
const BURN_SPAN: i64 = 30 * MINUTE;
/// Read at most this much per call (the first time it can be gigabytes): the rest next time.
const READ_BUDGET: u64 = 384 * 1024 * 1024;
const MOST_PROJECTS: usize = 5;
/// Folders below `projects` (a project, a session, its subagents …).
const DEEPEST: usize = 5;

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// One line of a log
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_write + self.cache_read
    }

    fn add(&mut self, other: &Tokens) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
    }
}

#[derive(Deserialize)]
struct RawLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    cwd: Option<String>,
    message: Option<RawMessage>,
}

#[derive(Deserialize)]
struct RawMessage {
    id: Option<String>,
    model: Option<String>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct RawUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

/// One answer of the model, as a log line tells it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub at: i64,
    /// Its message id and request id, hashed: the same answer again is the same key.
    pub key: Option<u64>,
    pub model: String,
    pub cwd: Option<String>,
    pub tokens: Tokens,
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else { return true };
    let mut from = 0;
    while let Some(at) = haystack[from..].iter().position(|&b| b == first) {
        let start = from + at;
        if haystack[start + 1..].starts_with(rest) {
            return true;
        }
        from = start + 1;
    }
    false
}

fn hash(parts: &[&str]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0)) {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash
}

/// An answer of the model with its usage (any other line: None). Lines that can't be one are
/// passed over without parsing them (most of the bytes are requests and tool output).
pub fn parse_line(line: &[u8]) -> Option<Entry> {
    if !contains(line, b"\"assistant\"") || !contains(line, b"\"usage\"") {
        return None;
    }
    let raw: RawLine = serde_json::from_slice(line).ok()?;
    if raw.kind.as_deref() != Some("assistant") {
        return None;
    }
    let message = raw.message?;
    let usage = message.usage?;
    let model = message.model.filter(|m| !m.is_empty() && !m.starts_with('<'))?;
    let at = parse_time(raw.timestamp.as_deref()?)?;
    let key = (message.id.is_some() || raw.request_id.is_some()).then(|| hash(&[message.id.as_deref().unwrap_or(""), raw.request_id.as_deref().unwrap_or("")]));
    let tokens = Tokens {
        input: usage.input_tokens.unwrap_or(0),
        output: usage.output_tokens.unwrap_or(0),
        cache_write: usage.cache_creation_input_tokens.unwrap_or(0),
        cache_read: usage.cache_read_input_tokens.unwrap_or(0),
    };
    Some(Entry { at, key, model, cwd: raw.cwd, tokens })
}

/// Days since 1970-01-01 of a date (proleptic Gregorian).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// "2026-12-07T15:53:50.161Z" (or with "+01:00") → Unix ms.
pub fn parse_time(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let number = |from: usize, len: usize| -> Option<i64> {
        let part = text.get(from..from + len)?;
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok()).flatten()
    };
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || !(bytes[10] == b'T' || bytes[10] == b' ') || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 2)?, number(8, 2)?);
    let (hour, minute, second) = (number(11, 2)?, number(14, 2)?, number(17, 2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut at = 19;
    let mut millis = 0;
    if bytes.get(at) == Some(&b'.') {
        let digits = bytes[at + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
        let fraction = &text[at + 1..at + 1 + digits];
        millis = fraction.chars().chain("000".chars()).take(3).collect::<String>().parse::<i64>().ok()?;
        at += 1 + digits;
    }
    let offset = match bytes.get(at) {
        None | Some(b'Z') | Some(b'z') => 0,
        Some(sign @ (b'+' | b'-')) => {
            let (h, m) = (number(at + 1, 2)?, number(at + 4, 2)?);
            let minutes = h * 60 + m;
            if *sign == b'+' { minutes } else { -minutes }
        }
        _ => return None,
    };
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset * 60;
    Some(seconds * 1000 + millis)
}

/// "claude-opus-5-5" → "Opus": the family the widget shows a bar for.
pub fn model_family(model: &str) -> String {
    let lower = model.to_lowercase();
    for (key, label) in [("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku"), ("fable", "Fable"), ("mythos", "Mythos")] {
        if lower.contains(key) {
            return label.into();
        }
    }
    let rest = lower.strip_prefix("claude-").unwrap_or(&lower);
    let word: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).take(16).collect();
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Andere".into(),
    }
}

/// How Claude Code names a project's log folder after the folder it was started in: every
/// character but a letter or a digit becomes a dash (`C:\Users\Alex\NOVA-main` → `C--Users-Alex-NOVA-main`).
pub fn log_folder_of(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// A project's name: the last part of the folder Claude Code ran in, else of the log's
/// project folder (which Claude Code names after the whole path).
pub fn project_name(cwd: Option<&str>, folder: &str) -> String {
    let from_cwd = cwd.and_then(|cwd| cwd.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next()).map(str::trim).filter(|n| !n.is_empty() && !n.ends_with(':'));
    let name = from_cwd.unwrap_or_else(|| folder.rsplit("--").next().unwrap_or(folder));
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    if name.is_empty() { "Projekt".into() } else { name }
}

// ---------------------------------------------------------------------------
// What was read: the answers of the last eight days
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub at: i64,
    pub model: u16,
    pub project: u16,
    pub tokens: Tokens,
}

#[derive(Default)]
struct Store {
    /// Per log: how far it was read (bytes).
    offsets: HashMap<PathBuf, u64>,
    events: Vec<Event>,
    /// The answers counted (key → when), to count each once.
    seen: HashMap<u64, i64>,
    models: Vec<String>,
    /// The projects' log folders (a project is the folder Claude Code was started in) …
    projects: Vec<String>,
    /// … and their names: the folder's own (true) once a line was written right there, else the
    /// last part of a folder below it.
    names: HashMap<u16, (bool, String)>,
    /// More was there than one call reads.
    behind: bool,
}

fn intern(list: &mut Vec<String>, name: String) -> u16 {
    if let Some(at) = list.iter().position(|n| *n == name) {
        return at as u16;
    }
    if list.len() >= u16::MAX as usize {
        return (list.len() - 1) as u16;
    }
    list.push(name);
    (list.len() - 1) as u16
}

impl Store {
    fn add(&mut self, entry: Entry, folder: &str, now: i64) {
        if entry.at < now - KEEP || entry.at > now + DAY {
            return;
        }
        if let Some(key) = entry.key {
            if self.seen.insert(key, entry.at).is_some() {
                return;
            }
        }
        let model = intern(&mut self.models, model_family(&entry.model));
        let project = intern(&mut self.projects, folder.to_string());
        let own = entry.cwd.as_deref().is_some_and(|cwd| log_folder_of(cwd).eq_ignore_ascii_case(folder));
        if self.names.get(&project).is_none_or(|(known, _)| own && !known) {
            self.names.insert(project, (own, project_name(entry.cwd.as_deref(), folder)));
        }
        self.events.push(Event { at: entry.at, model, project, tokens: entry.tokens });
    }

    /// The projects' names, by their index.
    fn project_names(&self) -> Vec<String> {
        self.projects.iter().enumerate().map(|(i, folder)| self.names.get(&(i as u16)).map_or_else(|| project_name(None, folder), |(_, name)| name.clone())).collect()
    }

    fn prune(&mut self, now: i64) {
        self.events.retain(|e| e.at >= now - KEEP);
        self.seen.retain(|_, at| *at >= now - KEEP);
    }
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

/// Claude Code's folder: where `CLAUDE_CONFIG_DIR` points, else `.claude` in the user's folder.
fn claude_folder() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).filter(|d| d.is_dir()) {
        return Some(dir);
    }
    std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".claude"))
}

fn is_log(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.ends_with(".jsonl") && !name.contains("credential")
}

fn modified_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Every log below `folder`: its path, length and when it last changed. Links aren't followed.
fn log_files(folder: &Path, depth: usize, found: &mut Vec<(PathBuf, u64, i64)>) {
    if depth > DEEPEST {
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            log_files(&path, depth + 1, found);
        } else if kind.is_file() && is_log(&path) {
            if let Ok(meta) = entry.metadata() {
                found.push((path, meta.len(), modified_ms(&meta)));
            }
        }
    }
}

/// Reads `path` from `offset` to its last complete line, at most about `budget` bytes, handing
/// each line on; returns how far it got. A last line without its newline is still being written.
pub fn read_new_lines(path: &Path, offset: u64, budget: u64, mut line: impl FnMut(&[u8])) -> std::io::Result<u64> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut buffer = Vec::new();
    let mut at = offset;
    while at - offset < budget {
        buffer.clear();
        let read = reader.read_until(b'\n', &mut buffer)?;
        if read == 0 || buffer.last() != Some(&b'\n') {
            break;
        }
        at += read as u64;
        line(&buffer);
    }
    Ok(at)
}

/// Reads what was added to the logs since the last time (newest logs first).
fn catch_up(store: &mut Store, projects: &Path, now: i64) {
    let mut files = Vec::new();
    log_files(projects, 0, &mut files);
    files.sort_by_key(|f| std::cmp::Reverse(f.2));
    let mut budget = READ_BUDGET;
    store.behind = false;
    for (path, len, modified) in files {
        let known = store.offsets.get(&path).copied();
        // Not touched in the kept span and never read: nothing in it counts.
        if known.is_none() && modified < now - KEEP {
            continue;
        }
        // Shorter than read: it was written anew (its answers are known and count once).
        let offset = known.filter(|&o| o <= len).unwrap_or(0);
        if offset == len {
            store.offsets.insert(path, offset);
            continue;
        }
        if budget == 0 {
            store.behind = true;
            break;
        }
        let folder = path.strip_prefix(projects).ok().and_then(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        let mut entries = Vec::new();
        let Ok(reached) = read_new_lines(&path, offset, budget, |line| entries.extend(parse_line(line))) else { continue };
        for entry in entries {
            store.add(entry, &folder, now);
        }
        budget = budget.saturating_sub(reached - offset);
        if reached < len && budget == 0 {
            store.behind = true;
        }
        store.offsets.insert(path, reached);
    }
    store.prune(now);
    store.events.sort_by_key(|e| e.at);
}

// ---------------------------------------------------------------------------
// What the widget shows
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUse {
    pub model: String,
    pub tokens: u64,
    pub output: u64,
    pub messages: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    /// Unix ms; it ends five hours later (the reset).
    pub start: i64,
    pub end: i64,
    pub tokens: Tokens,
    pub total: u64,
    pub messages: u32,
    pub models: Vec<ModelUse>,
    /// At the current pace, by the reset.
    pub projected: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayUse {
    pub start: i64,
    pub total: u64,
    pub models: Vec<ModelUse>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUse {
    pub name: String,
    pub total: u64,
    pub messages: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeUsage {
    /// Claude Code's logs are there (it is installed and was used).
    pub found: bool,
    /// Not everything is read yet (the first time): ask again soon.
    pub catching_up: bool,
    pub now: i64,
    /// The window running now (None: the next message starts one).
    pub window: Option<UsageWindow>,
    /// When the last window ended, if none runs.
    pub last_end: Option<i64>,
    pub last_at: Option<i64>,
    /// Tokens per minute over the last half hour.
    pub burn_per_minute: f64,
    /// The biggest window of the last seven days.
    pub peak_window: u64,
    /// One per day asked for (the last one is today).
    pub days: Vec<DayUse>,
    /// The most used projects since the first day asked for.
    pub projects: Vec<ProjectUse>,
}

fn by_model(events: &[Event], models: &[String]) -> Vec<ModelUse> {
    let mut sums: Vec<(u16, Tokens, u32)> = Vec::new();
    for event in events {
        match sums.iter_mut().find(|s| s.0 == event.model) {
            Some(sum) => {
                sum.1.add(&event.tokens);
                sum.2 += 1;
            }
            None => sums.push((event.model, event.tokens, 1)),
        }
    }
    let mut list: Vec<ModelUse> = sums.into_iter().map(|(model, tokens, messages)| ModelUse { model: models.get(model as usize).cloned().unwrap_or_default(), tokens: tokens.total(), output: tokens.output, messages }).collect();
    list.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.model.cmp(&b.model)));
    list
}

/// The answers (sorted by time) from `from` until before `to`.
fn in_span(events: &[Event], from: i64, to: i64) -> &[Event] {
    let first = events.partition_point(|e| e.at < from);
    let last = events.partition_point(|e| e.at < to);
    &events[first..last.max(first)]
}

/// The 5-hour windows of `events` (sorted by time): start and the range of their events.
pub fn usage_windows(events: &[Event]) -> Vec<(i64, std::ops::Range<usize>)> {
    let mut windows: Vec<(i64, std::ops::Range<usize>)> = Vec::new();
    for (i, event) in events.iter().enumerate() {
        match windows.last_mut() {
            Some((start, range)) if event.at < *start + WINDOW => range.end = i + 1,
            _ => windows.push((event.at - event.at.rem_euclid(HOUR), i..i + 1)),
        }
    }
    windows
}

/// Everything the widget shows, from the answers (sorted by time) at `now`, its days starting at
/// `day_starts` (local midnights, oldest first).
pub fn summarize(events: &[Event], models: &[String], projects: &[String], now: i64, day_starts: &[i64]) -> ClaudeUsage {
    let windows = usage_windows(events);
    let burn: u64 = events.iter().rev().take_while(|e| e.at > now - BURN_SPAN).filter(|e| e.at <= now).map(|e| e.tokens.total()).sum();
    let burn_per_minute = burn as f64 / (BURN_SPAN / MINUTE) as f64;
    let window = windows.last().filter(|(start, _)| *start <= now && now < start + WINDOW).map(|(start, range)| {
        let slice = &events[range.clone()];
        let mut tokens = Tokens::default();
        slice.iter().for_each(|e| tokens.add(&e.tokens));
        let total = tokens.total();
        let left = (start + WINDOW - now).max(0) as f64 / MINUTE as f64;
        UsageWindow { start: *start, end: start + WINDOW, tokens, total, messages: slice.len() as u32, models: by_model(slice, models), projected: total + (burn_per_minute * left).round() as u64 }
    });
    let last_end = if window.is_none() { windows.last().map(|(start, _)| start + WINDOW) } else { None };
    let peak_window = windows.iter().filter(|(start, _)| *start >= now - 7 * DAY).map(|(_, range)| events[range.clone()].iter().map(|e| e.tokens.total()).sum::<u64>()).max().unwrap_or(0);
    let days = day_starts
        .iter()
        .enumerate()
        .map(|(i, &start)| {
            let end = day_starts.get(i + 1).copied().unwrap_or(i64::MAX);
            let slice = in_span(events, start, end);
            DayUse { start, total: slice.iter().map(|e| e.tokens.total()).sum(), models: by_model(slice, models) }
        })
        .collect();
    // By name: the same folder's name from two places counts as one.
    let mut per_project: HashMap<&str, (u64, u32)> = HashMap::new();
    for event in in_span(events, day_starts.first().copied().unwrap_or(now - 7 * DAY), i64::MAX) {
        let sum = per_project.entry(projects.get(event.project as usize).map_or("Projekt", String::as_str)).or_default();
        sum.0 += event.tokens.total();
        sum.1 += 1;
    }
    let mut top: Vec<ProjectUse> = per_project.into_iter().map(|(name, (total, messages))| ProjectUse { name: name.to_string(), total, messages }).collect();
    top.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.name.cmp(&b.name)));
    top.truncate(MOST_PROJECTS);
    ClaudeUsage { found: true, catching_up: false, now, window, last_end, last_at: events.last().map(|e| e.at), burn_per_minute, peak_window, days, projects: top }
}

/// The days the page asks for: up to fourteen local midnights, oldest first, around now.
pub fn valid_day_starts(day_starts: &[i64], now: i64) -> bool {
    !day_starts.is_empty() && day_starts.len() <= 14 && day_starts.windows(2).all(|w| w[0] < w[1]) && day_starts.iter().all(|&d| d > now - 16 * DAY && d <= now + DAY)
}

fn usage(day_starts: &[i64]) -> ClaudeUsage {
    let now = now_ms();
    let projects = claude_folder().map(|folder| folder.join("projects")).filter(|p| p.is_dir());
    let Some(projects) = projects else {
        return ClaudeUsage { found: false, ..summarize(&[], &[], &[], now, day_starts) };
    };
    let mut guard = STORE.lock().unwrap_or_else(|p| p.into_inner());
    let store = guard.get_or_insert_with(Store::default);
    catch_up(store, &projects, now);
    let mut usage = summarize(&store.events, &store.models, &store.project_names(), now, day_starts);
    usage.catching_up = store.behind;
    usage
}

/// The Claude widget: the current 5-hour window, the days and projects (`day_starts`: the local
/// midnights of the days to show, oldest first).
#[tauri::command]
pub async fn dock_claude_usage<R: Runtime>(window: WebviewWindow<R>, day_starts: Vec<i64>) -> CommandResult<ClaudeUsage> {
    crate::dock::only_dock(&window)?;
    if !valid_day_starts(&day_starts, now_ms()) {
        return Err("Ungültige Tage".into());
    }
    tauri::async_runtime::spawn_blocking(move || usage(&day_starts)).await.map_err(|e| e.to_string())
}

// ===========================================================================
// App links: a WhatsApp chat, a Discord channel, a Start-menu app by its name
// ===========================================================================

/// The longest message NOVA types into a chat.
const LONGEST_TEXT: usize = 1000;
const LONGEST_APP_NAME: usize = 80;
const MOST_LOOKUPS: usize = 6;

/// A phone number as WhatsApp wants it: digits only, with the country code (no leading 0),
/// 6 to 15 of them (E.164).
pub fn valid_phone(phone: &str) -> bool {
    (6..=15).contains(&phone.len()) && phone.bytes().all(|b| b.is_ascii_digit()) && !phone.starts_with('0')
}

/// A message to type in: without control characters (line breaks stay), Windows' line ends as one.
fn clean_text(text: &str) -> String {
    text.replace("\r\n", "\n").chars().filter(|&c| c == '\n' || !c.is_control()).collect::<String>().trim().to_string()
}

/// The link that opens WhatsApp's chat with `phone`, `text` typed in (not sent); without a phone
/// WhatsApp asks whom to send `text` to.
pub fn whatsapp_link(phone: Option<&str>, text: Option<&str>) -> CommandResult<String> {
    let text = text.map(clean_text).filter(|t| !t.is_empty());
    if text.as_ref().is_some_and(|t| t.chars().count() > LONGEST_TEXT) {
        return Err(format!("Die Nachricht ist zu lang (höchstens {LONGEST_TEXT} Zeichen)."));
    }
    let mut parts = Vec::new();
    match phone {
        Some(phone) if valid_phone(phone) => parts.push(format!("phone={phone}")),
        Some(_) => return Err("Die Nummer braucht die Ländervorwahl, z. B. +49 170 1234567.".into()),
        None if text.is_none() => return Err("Wem soll ich schreiben?".into()),
        None => {}
    }
    if let Some(text) = text {
        parts.push(format!("text={}", crate::shell::encode_query(&text)));
    }
    Ok(format!("whatsapp://send?{}", parts.join("&")))
}

/// A Discord id (a "snowflake": digits).
fn valid_snowflake(id: &str) -> bool {
    (5..=25).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The link that opens a server (or "@me", the direct messages) and a channel in Discord's app.
pub fn discord_link(server: &str, channel: Option<&str>) -> CommandResult<String> {
    if server != "@me" && !valid_snowflake(server) {
        return Err("Das ist kein Discord-Server.".into());
    }
    match channel {
        Some(channel) if valid_snowflake(channel) => Ok(format!("discord://-/channels/{server}/{channel}")),
        Some(_) => Err("Das ist kein Discord-Kanal.".into()),
        None => Ok(format!("discord://-/channels/{server}")),
    }
}

/// A link of the shape NOVA builds above: its start, and only the characters those links have
/// (everything else in them is percent-encoded).
fn is_our_link(link: &str) -> bool {
    (link.starts_with("whatsapp://send?") || link.starts_with("discord://-/channels/")) && link.chars().all(|c| c.is_ascii_alphanumeric() || ":/?=&%._~*@-".contains(c))
}

/// Opens a link NOVA built above, and nothing else.
fn open_link(link: &str) -> CommandResult<()> {
    if !is_our_link(link) {
        return Err("Diesen Link öffnet NOVA nicht.".into());
    }
    crate::shell::run_program(link, "")
}

/// A Start-menu app's exact name (any case).
fn valid_app_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= LONGEST_APP_NAME && !name.chars().any(char::is_control)
}

/// When the Start menu was last looked at again for an app it didn't have.
static RESCANNED: Mutex<Option<Instant>> = Mutex::new(None);

/// The Start-menu app called exactly `name`: its name and what opens it. One that isn't known
/// makes NOVA look again (it may have just been installed), at most once a minute.
fn app_named<R: Runtime>(app: &AppHandle<R>, name: &str) -> Option<(String, PathBuf)> {
    let catalog = app.state::<AppCatalog>();
    let wanted = name.trim().to_lowercase();
    let find = |refresh: bool| catalog.scanned(refresh).ok().and_then(|(entries, _)| entries.into_iter().find(|e| e.name.to_lowercase() == wanted));
    let entry = find(false).or_else(|| {
        let mut last = RESCANNED.lock().unwrap_or_else(|p| p.into_inner());
        if last.is_some_and(|at| at.elapsed().as_secs() < 60) {
            return None;
        }
        *last = Some(Instant::now());
        find(true)
    })?;
    let path = catalog.resolve(&app.state::<Database>(), &entry.id).ok()?;
    Some((entry.name, path))
}

fn open_app_named<R: Runtime>(app: &AppHandle<R>, name: &str) -> CommandResult<()> {
    let (found, path) = app_named(app, name).ok_or_else(|| format!("{} ist auf diesem PC nicht installiert.", name.trim()))?;
    crate::shell::open_path(&path).map_err(|_| format!("{found} ließ sich nicht öffnen."))
}

/// An app the page asked for: its name in the Start menu and its icon.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppHit {
    pub name: String,
    /// PNG data URL.
    pub icon: Option<String>,
}

static ICONS: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

fn icon_for(name: &str, path: &Path) -> Option<String> {
    let key = name.to_lowercase();
    if let Some(known) = ICONS.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).get(&key) {
        return known.clone();
    }
    let icon = crate::shell::icon_data_url(path, 64).ok();
    let mut icons = ICONS.lock().unwrap_or_else(|p| p.into_inner());
    let icons = icons.get_or_insert_with(HashMap::new);
    if icons.len() > 40 {
        icons.clear();
    }
    icons.insert(key, icon.clone());
    icon
}

/// Opens the Start-menu app called exactly `name` ("Discord", "Claude", "WhatsApp" …).
#[tauri::command]
pub async fn dock_app_open<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, name: String) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    if !valid_app_name(&name) {
        return Err("Unbekannte App".into());
    }
    tauri::async_runtime::spawn_blocking(move || open_app_named(&app, &name)).await.map_err(|e| e.to_string())?
}

/// Which of the apps called `names` are installed, with their icons (None: not installed).
#[tauri::command]
pub async fn dock_app_lookup<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, names: Vec<String>) -> CommandResult<Vec<Option<AppHit>>> {
    crate::dock::only_dock(&window)?;
    if names.len() > MOST_LOOKUPS || !names.iter().all(|n| valid_app_name(n)) {
        return Err("Unbekannte App".into());
    }
    tauri::async_runtime::spawn_blocking(move || names.iter().map(|name| app_named(&app, name).map(|(name, path)| AppHit { icon: icon_for(&name, &path), name })).collect())
        .await
        .map_err(|e| e.to_string())
}

/// WhatsApp: the chat with `phone` (digits with the country code), `text` typed in but not sent;
/// only `text`: WhatsApp asks whom to; neither: the app opens.
#[tauri::command]
pub async fn dock_whatsapp_open<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, phone: Option<String>, text: Option<String>) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let text = text.filter(|t| !t.trim().is_empty());
    if phone.is_none() && text.is_none() {
        return tauri::async_runtime::spawn_blocking(move || open_app_named(&app, "WhatsApp")).await.map_err(|e| e.to_string())?;
    }
    let link = whatsapp_link(phone.as_deref(), text.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || open_link(&link)).await.map_err(|e| e.to_string())?
}

/// Discord: a server's channel (`server` "@me": a direct message), or without one the app.
#[tauri::command]
pub async fn dock_discord_open<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, server: Option<String>, channel: Option<String>) -> CommandResult<()> {
    crate::dock::only_dock(&window)?;
    let Some(server) = server else {
        return tauri::async_runtime::spawn_blocking(move || open_app_named(&app, "Discord")).await.map_err(|e| e.to_string())?;
    };
    let link = discord_link(&server, channel.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || open_link(&link)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"parentUuid":"a","isSidechain":false,"message":{"model":"claude-opus-5-5","id":"msg_01","type":"message","role":"assistant","content":[{"type":"text","text":"Hallo \"usage\""}],"usage":{"input_tokens":2,"cache_creation_input_tokens":500,"cache_read_input_tokens":4000,"output_tokens":120,"service_tier":"standard"}},"requestId":"req_01","type":"assistant","uuid":"u1","timestamp":"2026-12-07T15:53:50.161Z","cwd":"C:\\Users\\Alex\\Documents\\NOVA-main","sessionId":"s"}"#;

    #[test]
    fn reads_an_answer_and_nothing_else() {
        let entry = parse_line(ANSWER.as_bytes()).expect("an answer");
        assert_eq!(entry.model, "claude-opus-5-5");
        assert_eq!(entry.tokens, Tokens { input: 2, output: 120, cache_write: 500, cache_read: 4000 });
        assert_eq!(entry.tokens.total(), 4622);
        assert_eq!(entry.at, parse_time("2026-12-07T15:53:50.161Z").unwrap());
        assert_eq!(project_name(entry.cwd.as_deref(), "x"), "NOVA-main");
        // The same answer in its next content block: the same key.
        let again = parse_line(ANSWER.replace("Hallo", "Weiter").as_bytes()).unwrap();
        assert_eq!(entry.key, again.key);
        assert_ne!(entry.key, parse_line(ANSWER.replace("req_01", "req_02").as_bytes()).unwrap().key);
        // A user's line, a synthetic answer, broken JSON: nothing.
        assert!(parse_line(br#"{"type":"user","message":{"role":"user","content":"\"assistant\" \"usage\""},"timestamp":"2026-12-07T15:53:50Z"}"#).is_none());
        assert!(parse_line(ANSWER.replace("claude-opus-5-5", "<synthetic>").as_bytes()).is_none());
        assert!(parse_line(&ANSWER.as_bytes()[..80]).is_none());
        assert!(parse_line(b"").is_none());
    }

    #[test]
    fn reads_times_the_way_the_logs_write_them() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("1970-01-01T00:00:01.5Z"), Some(1500));
        assert_eq!(parse_time("2000-03-01T00:00:00.000Z"), Some(951_868_800_000));
        assert_eq!(parse_time("2026-12-14T17:00:00+01:00"), parse_time("2026-12-14T16:00:00Z"));
        assert_eq!(parse_time("2024-02-29T12:00:00Z").map(|t| t % 86_400_000), Some(12 * 3_600_000));
        assert!(parse_time("gestern").is_none());
        assert!(parse_time("2026-13-01T00:00:00Z").is_none());
        assert!(parse_time("2026-12-01T00:00:00#").is_none());
    }

    #[test]
    fn names_models_and_projects_shortly() {
        assert_eq!(model_family("claude-opus-5-5"), "Opus");
        assert_eq!(model_family("claude-sonnet-4-6[1m]"), "Sonnet");
        assert_eq!(model_family("claude-haiku-5-5"), "Haiku");
        assert_eq!(model_family("claude-fable-5-2"), "Fable");
        assert_eq!(model_family("claude-nova-9"), "Nova");
        assert_eq!(model_family("7"), "Andere");
        assert_eq!(project_name(Some("C:\\Users\\Alex\\Documents\\BOOT\\"), "x"), "BOOT");
        assert_eq!(project_name(Some("/home/luca/code/app"), "x"), "app");
        assert_eq!(project_name(Some("C:\\"), "C--Users-Alex"), "Users-Alex");
        assert_eq!(project_name(None, "C--Users-Alex-Documents-BOOT"), "Users-Alex-Documents-BOOT");
        assert_eq!(log_folder_of("C:\\Users\\Alex\\Documents\\NOVA-main"), "C--Users-Alex-Documents-NOVA-main");
        assert_eq!(log_folder_of("C:\\Users\\Alex\\AppData\\Local\\Temp\\boot e2e.proj"), "C--Users-Alex-AppData-Local-Temp-boot-e2e-proj");
    }

    fn event(minutes: i64, model: u16, total: u64) -> Event {
        Event { at: minutes * MINUTE, model, project: model, tokens: Tokens { input: 0, output: total / 10, cache_write: 0, cache_read: total - total / 10 } }
    }

    #[test]
    fn counts_in_five_hour_windows_from_the_full_hour() {
        // 10:20 → the window 10:00–15:00; 14:59 still in it; 15:10 starts the next (15:00–20:00).
        let events = [event(10 * 60 + 20, 0, 100), event(14 * 60 + 59, 0, 100), event(15 * 60 + 10, 1, 50), event(16 * 60, 1, 50)];
        let windows = usage_windows(&events);
        assert_eq!(windows.iter().map(|(start, range)| (start / HOUR, range.clone())).collect::<Vec<_>>(), vec![(10, 0..2), (15, 2..4)]);
        // A gap of more than five hours: a new window at the next message's hour.
        let gap = [event(60, 0, 1), event(60 * 9 + 30, 0, 1)];
        assert_eq!(usage_windows(&gap).iter().map(|(s, _)| s / HOUR).collect::<Vec<_>>(), vec![1, 9]);
    }

    #[test]
    fn sums_the_window_the_days_and_the_pace() {
        let models = vec!["Opus".to_string(), "Sonnet".to_string()];
        let projects = vec!["NOVA".to_string(), "BOOT".to_string()];
        let events = [event(9 * 60, 1, 1000), event(15 * 60 + 10, 0, 300), event(16 * 60 + 40, 1, 600), event(16 * 60 + 50, 0, 300)];
        let now = 17 * HOUR;
        let usage = summarize(&events, &models, &projects, now, &[0, 12 * HOUR]);
        let window = usage.window.clone().expect("a window runs");
        assert_eq!((window.start, window.end), (15 * HOUR, 20 * HOUR));
        assert_eq!((window.total, window.messages), (1200, 3));
        assert_eq!(window.models[0], ModelUse { model: "Opus".into(), tokens: 600, output: 60, messages: 2 });
        // 900 tokens in the last 30 minutes: 30 a minute, three hours left → 5400 more.
        assert_eq!(usage.burn_per_minute, 30.0);
        assert_eq!(window.projected, 1200 + 5400);
        assert_eq!(usage.days.iter().map(|d| d.total).collect::<Vec<_>>(), vec![1000, 1200]);
        assert_eq!(usage.projects[0], ProjectUse { name: "BOOT".into(), total: 1600, messages: 2 });
        assert_eq!(usage.peak_window, 1200);
        assert_eq!(usage.last_at, Some(16 * HOUR + 50 * MINUTE));
        // Later, after the reset: no window, and when the last one ended.
        let later = summarize(&events, &models, &projects, 21 * HOUR, &[0]);
        assert!(later.window.is_none());
        assert_eq!(later.last_end, Some(20 * HOUR));
        assert_eq!(later.burn_per_minute, 0.0);
    }

    #[test]
    fn reads_only_whole_lines_and_each_answer_once() {
        let folder = std::env::temp_dir().join(format!("nova-claude-usage-{}", std::process::id()));
        let project = folder.join("C--Users-Alex-Documents-NOVA-main");
        std::fs::create_dir_all(&project).unwrap();
        let log = project.join("session.jsonl");
        let now = parse_time("2026-12-07T18:00:00Z").unwrap();
        let second = ANSWER.replace("msg_01", "msg_02").replace("req_01", "req_02");
        // The second answer is still being written: no newline yet.
        std::fs::write(&log, format!("{ANSWER}\n{ANSWER}\n{{\"type\":\"user\"}}\n{}", &second[..60])).unwrap();
        std::fs::write(project.join(".credentials.jsonl"), format!("{ANSWER}\n")).unwrap();
        let mut store = Store::default();
        catch_up(&mut store, &folder, now);
        assert_eq!(store.events.len(), 1, "the repeated block counts once, the half line waits, no credentials file");
        std::fs::write(&log, format!("{ANSWER}\n{ANSWER}\n{{\"type\":\"user\"}}\n{second}\n")).unwrap();
        catch_up(&mut store, &folder, now);
        assert_eq!(store.events.len(), 2);
        assert_eq!(store.offsets.get(&log).copied(), Some(std::fs::metadata(&log).unwrap().len()));
        // Written anew (shorter): read again from the start, nothing counted twice.
        std::fs::write(&log, format!("{second}\n")).unwrap();
        catch_up(&mut store, &folder, now);
        assert_eq!(store.events.len(), 2);
        assert_eq!(store.project_names(), vec!["NOVA-main".to_string()]);
        // A line from a folder below the project: still the project, under its own name.
        let below = ANSWER.replace("msg_01", "msg_03").replace("NOVA-main\"", "NOVA-main\\\\src-tauri\"");
        assert!(below.contains("src-tauri"));
        store.add(parse_line(below.as_bytes()).unwrap(), "C--Users-Alex-Documents-NOVA-main", now);
        assert_eq!(store.project_names(), vec!["NOVA-main".to_string()]);
        assert_eq!(store.events.iter().map(|e| e.project).collect::<Vec<_>>(), vec![0, 0, 0]);
        // Eight days later everything is gone.
        catch_up(&mut store, &folder, now + 9 * DAY);
        assert!(store.events.is_empty() && store.seen.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// On this PC: the real logs, how long the first and the next reading take, what comes out.
    #[test]
    #[ignore]
    fn reads_the_real_logs() {
        let now = now_ms();
        let days: Vec<i64> = (0..7).rev().map(|d| now - now.rem_euclid(DAY) - d * DAY).collect();
        for round in 0..3 {
            let started = Instant::now();
            let usage = usage(&days);
            let json = serde_json::to_string(&usage).unwrap();
            println!("round {round}: {:?}, catching up {}, {} bytes", started.elapsed(), usage.catching_up, json.len());
            if round == 2 {
                println!("{}", serde_json::to_string_pretty(&usage).unwrap());
            }
        }
    }

    #[test]
    fn asks_for_sane_days_only() {
        let now = 100 * DAY;
        assert!(valid_day_starts(&[now - 6 * DAY, now - 5 * DAY, now - HOUR], now));
        assert!(!valid_day_starts(&[], now));
        assert!(!valid_day_starts(&[now - DAY, now - 2 * DAY], now));
        assert!(!valid_day_starts(&[now - 40 * DAY], now));
        assert!(!valid_day_starts(&vec![now; 15], now));
    }

    #[test]
    fn builds_whatsapp_links_from_checked_parts_only() {
        assert_eq!(whatsapp_link(Some("491701234567"), None).unwrap(), "whatsapp://send?phone=491701234567");
        assert_eq!(whatsapp_link(Some("491701234567"), Some(" Bin gleich da & komme 10 Min. später\r\n:) ")).unwrap(), "whatsapp://send?phone=491701234567&text=Bin%20gleich%20da%20%26%20komme%2010%20Min.%20sp%C3%A4ter%0A%3A%29");
        assert_eq!(whatsapp_link(None, Some("Hallo")).unwrap(), "whatsapp://send?text=Hallo");
        assert!(whatsapp_link(None, Some("  ")).is_err());
        assert!(whatsapp_link(Some("01701234567"), None).is_err(), "no country code");
        assert!(whatsapp_link(Some("+491701234567"), None).is_err());
        assert!(whatsapp_link(Some("12345"), None).is_err());
        assert!(whatsapp_link(Some("1234567890123456"), None).is_err());
        assert!(whatsapp_link(Some("4917012&text=x"), None).is_err());
        assert!(whatsapp_link(Some("491701234567"), Some(&"x".repeat(1001))).is_err());
        assert!(whatsapp_link(Some("491701234567"), Some("a\u{0}b\u{1b}c")).unwrap().ends_with("text=abc"));
    }

    #[test]
    fn builds_discord_links_from_ids_only() {
        assert_eq!(discord_link("123456789012345678", Some("987654321098765432")).unwrap(), "discord://-/channels/123456789012345678/987654321098765432");
        assert_eq!(discord_link("@me", Some("987654321098765432")).unwrap(), "discord://-/channels/@me/987654321098765432");
        assert_eq!(discord_link("@me", None).unwrap(), "discord://-/channels/@me");
        assert!(discord_link("../../evil", None).is_err());
        assert!(discord_link("123456789012345678", Some("1/2")).is_err());
    }

    #[test]
    fn opens_only_its_own_links() {
        // (Only the check: a test never opens anything.)
        assert!(is_our_link(&whatsapp_link(Some("491701234567"), Some("Bin gleich da! (10 Min.) *grins* 50% ~ok")).unwrap()));
        assert!(is_our_link(&discord_link("@me", Some("123456789012345678")).unwrap()));
        assert!(!is_our_link("https://example.com"));
        assert!(!is_our_link("whatsapp://send?phone=49 170"));
        assert!(!is_our_link("discord://-/channels/1\"x"));
        assert!(!is_our_link("whatsapp://send?phone=1&text=\\\\server\\x"));
        assert!(valid_app_name("Discord") && valid_app_name("Claude"));
        assert!(!valid_app_name("") && !valid_app_name("a\nb") && !valid_app_name(&"x".repeat(81)));
    }
}
