//! "Einmal pro Woche aufräumen": off until the user switches it on. When its time has come and
//! nobody is using the PC, NOVA clears old temporary files by itself and looks at the rest. The
//! rest is only ever reported, on the page and in a notification: duplicates, the desktop and
//! leftovers are the user's to decide.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use super::walk::Gate;
use super::{desktop, duplicates, places};
use crate::agent::cleanup::{self, Group};
use crate::storage::{self, now_millis, Database};

const KEY: &str = "nova.tidy.regular";
const REPORT_KEY: &str = "nova.tidy.report";
/// Nobody touched the PC for this long before it starts.
const IDLE_TO_START: u64 = 5 * 60;
/// And it waits as soon as somebody is back.
const IDLE_TO_GO_ON: u64 = 30;
/// Smaller duplicates aren't worth a notification.
const LEAST_DUPLICATE: u64 = 1024 * 1024;
const MINUTES_PER_WEEK: i64 = 7 * 24 * 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    pub enabled: bool,
    /// 0 is Sunday, like everywhere in NOVA.
    pub weekday: u8,
    /// "HH:MM"; when the PC is off or in use then, the next quiet moment counts.
    pub time: String,
    /// Clears old temporary files. The only part that does something.
    pub temp: bool,
    /// These only look and report.
    pub duplicates: bool,
    pub desktop: bool,
    pub leftovers: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Plan { enabled: false, weekday: 0, time: "18:00".into(), temp: true, duplicates: true, desktop: true, leftovers: true }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    plan: Plan,
    /// Since when this plan counts, and when it last ran (Unix ms).
    since: i64,
    last_run: i64,
}

/// What the last round did and found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Report {
    pub at: i64,
    pub freed_bytes: u64,
    pub duplicate_files: usize,
    pub duplicate_bytes: u64,
    pub desktop_files: usize,
    pub leftover_bytes: u64,
}

impl Report {
    fn found_something(&self) -> bool {
        self.duplicate_files > 0 || self.desktop_files > 0 || self.leftover_bytes > 0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    #[serde(flatten)]
    plan: Plan,
    last_run: Option<i64>,
    running: bool,
    report: Option<Report>,
}

static RUNNING: AtomicBool = AtomicBool::new(false);

fn saved(db: &Database) -> Saved {
    db.with(|c| storage::kv_get(c, KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn save(db: &Database, saved: &Saved) -> Result<(), String> {
    let raw = serde_json::to_string(saved).map_err(|e| e.to_string())?;
    db.with(|c| storage::kv_set(c, KEY, &raw))
}

pub fn view(db: &Database) -> View {
    let saved = saved(db);
    let report = db.with(|c| storage::kv_get(c, REPORT_KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok());
    View { plan: saved.plan, last_run: (saved.last_run > 0).then_some(saved.last_run), running: RUNNING.load(Ordering::SeqCst), report }
}

pub fn set(db: &Database, plan: Plan) -> Result<View, String> {
    if minutes_of(&plan.time).is_none() || plan.weekday > 6 {
        return Err("Wähl einen Wochentag und eine Uhrzeit.".into());
    }
    if plan.enabled && !(plan.temp || plan.duplicates || plan.desktop || plan.leftovers) {
        return Err("Wähl mindestens einen Teil aus.".into());
    }
    let before = saved(db);
    // A new time starts counting now: a moment that already passed this week isn't caught up.
    let same_time = before.plan.enabled && before.plan.weekday == plan.weekday && before.plan.time == plan.time;
    let since = if same_time { before.since } else { now_millis() };
    save(db, &Saved { plan, since, last_run: before.last_run })?;
    Ok(view(db))
}

/// The user has read the report.
pub fn dismiss(db: &Database) -> Result<(), String> {
    db.with(|c| storage::kv_set(c, REPORT_KEY, "null"))
}

fn minutes_of(time: &str) -> Option<i64> {
    let (hours, minutes) = time.split_once(':')?;
    let (hours, minutes) = (hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?);
    (time.len() == 5 && hours < 24 && minutes < 60).then_some(i64::from(hours * 60 + minutes))
}

/// Minutes since Sunday 00:00, from "Saturday, 2026-11-07 14:03".
fn week_minute(text: &str) -> Option<i64> {
    let (day, rest) = text.split_once(", ")?;
    let day = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"].iter().position(|name| *name == day)? as i64;
    Some(day * 24 * 60 + minutes_of(rest.split_once(' ')?.1)?)
}

/// Whether the planned moment has passed since the last round; a missed one is caught up.
fn is_due(saved: &Saved, now: i64, week_minute: i64) -> bool {
    let Some(at) = minutes_of(&saved.plan.time) else { return false };
    if !saved.plan.enabled {
        return false;
    }
    let planned = i64::from(saved.plan.weekday) * 24 * 60 + at;
    let ago = (week_minute - planned).rem_euclid(MINUTES_PER_WEEK);
    saved.last_run.max(saved.since) < now - ago * 60_000
}

/// Seconds since the last key or mouse movement.
fn idle_seconds() -> u64 {
    u64::from(crate::wake::mic::input_idle_ms()) / 1000
}

#[cfg(windows)]
fn on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: fills a plain struct.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.ACLineStatus == 0
}

#[cfg(not(windows))]
fn on_battery() -> bool {
    false
}

/// Every few seconds from NOVA's background thread: starts a round when its time has come.
pub fn tick<R: Runtime>(app: &AppHandle<R>) {
    super::space::forget_when_idle();
    if RUNNING.load(Ordering::SeqCst) {
        return;
    }
    let db = app.state::<Database>();
    let saved = saved(&db);
    if !saved.plan.enabled {
        return;
    }
    let Some(week_minute) = week_minute(&crate::agent::local_time()) else { return };
    if !is_due(&saved, now_millis(), week_minute) || idle_seconds() < IDLE_TO_START || on_battery() || crate::assistant::fullscreen_in_front() || duplicates::is_running() {
        return;
    }
    // Written down first: a round that crashes isn't started over every few seconds.
    if save(&db, &Saved { last_run: now_millis(), ..saved.clone() }).is_err() {
        return;
    }
    RUNNING.store(true, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        let report = round(&app, &saved.plan);
        RUNNING.store(false, Ordering::SeqCst);
        if let Ok(raw) = serde_json::to_string(&report) {
            let _ = app.state::<Database>().with(|c| storage::kv_set(c, REPORT_KEY, &raw));
        }
        if let Some(text) = words(&report) {
            crate::assistant::notify(&app, "NOVA hat aufgeräumt", &text);
        }
    });
}

fn round<R: Runtime>(app: &AppHandle<R>, plan: &Plan) -> Report {
    let db = app.state::<Database>();
    let mut report = Report { at: now_millis(), ..Report::default() };
    if plan.temp {
        report.freed_bytes = cleanup::clear_group(Group::Temp).unwrap_or(0);
    }
    if plan.desktop {
        report.desktop_files = desktop::waiting(desktop::DEFAULT_AGE);
    }
    if plan.leftovers {
        let installers: u64 = cleanup::downloads().0.iter().map(|file| file.size).sum();
        report.leftover_bytes = installers + cleanup::group_size(Group::RecycleBin).0 + cleanup::group_size(Group::CrashDumps).0;
    }
    if plan.duplicates {
        let gate = Gate::new(|| crate::assistant::fullscreen_in_front() || idle_seconds() < IDLE_TO_GO_ON);
        // Cancelled means the user is looking for themselves: then they don't need a report.
        if let Some(found) = duplicates::search(places::all(&db), LEAST_DUPLICATE, gate, || false) {
            (report.duplicate_files, report.duplicate_bytes) = (found.extra, found.bytes);
        }
    }
    report
}

fn size(bytes: u64) -> String {
    crate::agent::tools::human_size(bytes as i64)
}

/// The notification; nothing when there is nothing worth a word.
fn words(report: &Report) -> Option<String> {
    let mut found = Vec::new();
    if report.duplicate_files > 0 {
        found.push(format!("{} ({})", if report.duplicate_files == 1 { "1 doppelte Datei".into() } else { format!("{} doppelte Dateien", report.duplicate_files) }, size(report.duplicate_bytes)));
    }
    if report.desktop_files > 0 {
        found.push(if report.desktop_files == 1 { "1 Datei auf dem Desktop".into() } else { format!("{} Dateien auf dem Desktop", report.desktop_files) });
    }
    if report.leftover_bytes >= 100 * 1024 * 1024 {
        found.push(format!("{} in Papierkorb und alten Installern", size(report.leftover_bytes)));
    }
    let freed = (report.freed_bytes >= 1024 * 1024).then(|| format!("{} temporäre Dateien sind weg.", size(report.freed_bytes)));
    if found.is_empty() || !report.found_something() {
        return freed;
    }
    Some(format!("{}Dabei gefunden: {}. Schau es dir unter „Aufräumen“ an, NOVA löscht davon nichts allein.", freed.map(|freed| format!("{freed} ")).unwrap_or_default(), found.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60_000;
    const NOW: i64 = 1_790_000_000_000;

    fn plan(weekday: u8, time: &str) -> Plan {
        Plan { enabled: true, weekday, time: time.into(), ..Plan::default() }
    }

    #[test]
    fn is_off_until_switched_on() {
        let db = Database::in_memory_for_tests();
        let view = view(&db);
        assert!(!view.plan.enabled && view.last_run.is_none() && view.report.is_none());
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!((json["enabled"].as_bool(), json["time"].as_str()), (Some(false), Some("18:00")), "flat for the page");
        assert!(!is_due(&Saved::default(), NOW, 0));
    }

    #[test]
    fn knows_when_its_moment_has_passed() {
        // Saturday 14:03 in minutes since Sunday.
        let now = week_minute("Saturday, 2026-11-07 14:03").unwrap();
        assert_eq!(now, 6 * 1440 + 843);
        let due = |plan: Plan, since: i64, last_run: i64| is_due(&Saved { plan, since, last_run }, NOW, now);
        assert!(due(plan(6, "14:00"), NOW - 10 * MINUTE, 0));
        assert!(!due(plan(6, "14:10"), NOW - 10 * MINUTE, 0), "not yet");
        assert!(!due(plan(6, "14:00"), NOW - MINUTE, 0), "switched on afterwards");
        assert!(!due(plan(6, "14:00"), 0, NOW - 2 * MINUTE), "ran already");
        assert!(due(plan(3, "18:00"), 0, NOW - 7 * 1440 * MINUTE), "the PC was off on Wednesday: caught up");
        assert!(!due(plan(3, "18:00"), 0, NOW - 2 * 1440 * MINUTE), "ran on Thursday");
        assert!(!due(Plan { enabled: false, ..plan(6, "14:00") }, 0, 0));
    }

    #[test]
    fn a_new_time_starts_counting_now() {
        let db = Database::in_memory_for_tests();
        assert!(set(&db, plan(7, "18:00")).is_err() && set(&db, plan(1, "24:00")).is_err());
        assert!(set(&db, Plan { temp: false, duplicates: false, desktop: false, leftovers: false, ..plan(1, "18:00") }).is_err());
        set(&db, plan(1, "18:00")).unwrap();
        let first = saved(&db);
        assert!(first.since > 0);
        set(&db, Plan { desktop: false, ..plan(1, "18:00") }).unwrap();
        assert_eq!(saved(&db).since, first.since, "another part, same time");
    }

    #[test]
    fn says_what_it_did_and_what_is_left_to_decide() {
        assert_eq!(words(&Report::default()), None, "nothing to say");
        let gb = 1024 * 1024 * 1024;
        assert_eq!(words(&Report { freed_bytes: 3 * gb / 2, ..Report::default() }).unwrap(), "1,5 GB temporäre Dateien sind weg.");
        let text = words(&Report { freed_bytes: gb, duplicate_files: 14, duplicate_bytes: 3 * gb, desktop_files: 1, leftover_bytes: 5, ..Report::default() }).unwrap();
        assert!(text.contains("14 doppelte Dateien (3,0 GB), 1 Datei auf dem Desktop.") && text.contains("nichts allein"), "{text}");
        let db = Database::in_memory_for_tests();
        db.with(|c| storage::kv_set(c, REPORT_KEY, r#"{"at":5,"desktopFiles":2}"#)).unwrap();
        assert_eq!(view(&db).report.unwrap().desktop_files, 2);
        dismiss(&db).unwrap();
        assert_eq!(view(&db).report, None);
    }
}
