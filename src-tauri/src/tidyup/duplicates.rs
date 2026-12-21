//! Doppelte Dateien: files with exactly the same contents. Looks at sizes first, then at the
//! start and the end, and reads only what is still equal from front to back. For every group
//! NOVA suggests one file to keep and says why; what goes is the user's choice, and it goes
//! to the Recycle Bin only (see `recycle`), after checking once more that the kept one is
//! still there and still the same.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::places::{self, Place};
use super::walk::{self, Gate, Gentle};

/// How much of the start and the end is compared first.
const PEEK: u64 = 16 * 1024;
const CHUNK: usize = 1024 * 1024;
/// How many groups the page gets at once; the ones that win the most space come first.
const SHOWN_GROUPS: usize = 200;
/// Shortcuts and settings of folders are often equal and never in the way; the rest is unfinished.
const IGNORED: &[&str] = &["lnk", "url", "ini", "tmp", "crdownload", "part", "partial", "opdownload"];
/// Files of creative programs; pictures and sounds next to them are usually used by them.
const CREATIVE: &[&str] = &[
    "blend", "psd", "psb", "aep", "prproj", "c4d", "max", "ma", "mb", "flp", "als", "cpr", "veg", "drp", "afphoto", "afdesign", "indd", "ai", "xcf", "kra", "skp", "dwg", "f3d", "rbxl", "rbxlx",
];
const BACKUP_WORDS: &[&str] = &["backup", "sicherung", "sicherheitskopie", "archiv"];

type Hash = [u8; 32];

#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
}

/// Why a copy may be there on purpose; those are never ticked by NOVA.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Care {
    None,
    /// Next to a project of a creative program.
    Project,
    Backup,
}

#[derive(Debug, Clone, PartialEq)]
struct Copy {
    file: Candidate,
    care: Care,
    keep: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Group {
    id: u64,
    hash: Hash,
    size: u64,
    copies: Vec<Copy>,
    /// Why the suggested one stays.
    reason: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Looking,
    Comparing,
    Removing,
    Done,
    Cancelled,
}

#[derive(Default)]
struct Job {
    run: u64,
    phase: Phase,
    gate: Option<Arc<Gate>>,
    files: u64,
    /// Bytes compared out of `total`.
    done: u64,
    total: u64,
    /// Left out because they only lie in the cloud.
    cloud: u64,
    places: Vec<Place>,
    groups: Vec<Group>,
    finished_at: Option<i64>,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

fn job<T>(work: impl FnOnce(&mut Job) -> T) -> T {
    let mut guard = JOB.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work(guard.get_or_insert_with(Job::default))
}

// ---------------------------------------------------------------------------
// Finding
// ---------------------------------------------------------------------------

/// Told while it works: files seen so far, or bytes compared and bytes to compare.
type Progress<'a> = &'a dyn Fn(Phase, u64, u64);

/// Every file of at least `least` bytes, and how many lie only in the cloud. None when cancelled.
fn collect(roots: &[PathBuf], least: u64, gate: &Gate, progress: Progress) -> Option<(Vec<Candidate>, u64)> {
    let mut files = Vec::new();
    let mut seen: u64 = 0;
    let mut cloud = 0;
    for root in roots {
        cloud += walk::each_file(root, gate, &mut |path, meta| {
            seen += 1;
            if seen.is_multiple_of(256) {
                progress(Phase::Looking, seen, 0);
            }
            // An empty file has no contents to be equal.
            if meta.len() >= least.max(1) && !IGNORED.contains(&walk::extension(&path).as_str()) {
                files.push(Candidate { size: meta.len(), modified: meta.modified().ok(), created: meta.created().ok(), path });
            }
        })?;
    }
    progress(Phase::Looking, seen, 0);
    Some((files, cloud))
}

/// Opens a file for comparing, unless reading it would download it or it is no longer what it was.
fn open_unchanged(file: &Candidate) -> Option<File> {
    let opened = File::open(&file.path).ok()?;
    let meta = opened.metadata().ok()?;
    (meta.is_file() && meta.len() == file.size && !walk::in_the_cloud(walk::attributes(&meta))).then_some(opened)
}

/// The start and the end: enough to tell nearly all different files apart.
fn peek(opened: &mut File, size: u64) -> std::io::Result<Hash> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; PEEK.min(size) as usize];
    opened.read_exact(&mut buffer)?;
    hash.update(&buffer);
    if size > PEEK {
        let rest = PEEK.min(size - PEEK);
        opened.seek(SeekFrom::End(-(rest as i64)))?;
        buffer.resize(rest as usize, 0);
        opened.read_exact(&mut buffer)?;
        hash.update(&buffer);
    }
    Ok(hash.finalize().into())
}

/// The whole file. None: cancelled or unreadable.
fn full(opened: &mut File, gate: &Gate, read: &mut dyn FnMut(u64)) -> Option<Hash> {
    opened.seek(SeekFrom::Start(0)).ok()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    loop {
        if !gate.pass() {
            return None;
        }
        let got = opened.read(&mut buffer).ok()?;
        if got == 0 {
            return Some(hash.finalize().into());
        }
        hash.update(&buffer[..got]);
        read(got as u64);
    }
}

/// Files with equal contents, at least two each. None when cancelled.
fn find(files: Vec<Candidate>, gate: &Gate, progress: Progress) -> Option<Vec<(Hash, Vec<Candidate>)>> {
    let mut by_size: HashMap<u64, Vec<Candidate>> = HashMap::new();
    for file in files {
        by_size.entry(file.size).or_default().push(file);
    }
    let mut alike: Vec<Vec<Candidate>> = Vec::new();
    for (size, files) in by_size.into_iter().filter(|(_, files)| files.len() > 1) {
        let mut known = Vec::new();
        let mut by_peek: HashMap<Hash, Vec<Candidate>> = HashMap::new();
        for file in files {
            if !gate.pass() {
                return None;
            }
            let Some(mut opened) = open_unchanged(&file) else { continue };
            // A second name of the same file takes no space; removing it would win nothing.
            if let Some(identity) = walk::identity(&opened) {
                if known.contains(&identity) {
                    continue;
                }
                known.push(identity);
            }
            if let Ok(hash) = peek(&mut opened, size) {
                by_peek.entry(hash).or_default().push(file);
            }
        }
        alike.extend(by_peek.into_values().filter(|files| files.len() > 1));
    }
    let total = alike.iter().flatten().map(|file| file.size).sum();
    let mut done = 0;
    progress(Phase::Comparing, 0, total);
    alike.sort_by_key(|files| Reverse(files[0].size * (files.len() as u64 - 1)));
    let mut equal: Vec<(Hash, Vec<Candidate>)> = Vec::new();
    for files in alike {
        let mut by_hash: HashMap<Hash, Vec<Candidate>> = HashMap::new();
        for file in files {
            let before = done;
            let size = file.size;
            if let Some(mut opened) = open_unchanged(&file) {
                let hash = full(&mut opened, gate, &mut |bytes| {
                    done += bytes;
                    progress(Phase::Comparing, done, total);
                });
                if let Some(hash) = hash {
                    by_hash.entry(hash).or_default().push(file);
                }
            }
            if gate.is_cancelled() {
                return None;
            }
            done = before + size;
        }
        equal.extend(by_hash.into_iter().filter(|(_, files)| files.len() > 1));
    }
    Some(equal)
}

// ---------------------------------------------------------------------------
// Which one stays
// ---------------------------------------------------------------------------

/// "Foto (1)", "Foto - Kopie", "Kopie von Foto", "Foto - Copy (2)": named by Windows or a browser.
fn looks_copied(name: &str) -> bool {
    let stem = Path::new(name).file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let numbered = stem.strip_suffix(')').and_then(|rest| rest.rsplit_once('(')).is_some_and(|(before, number)| !before.trim().is_empty() && (1..=2).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit()));
    numbered || ["- kopie", "_kopie", "- copy", "_copy"].iter().any(|end| stem.ends_with(end)) || stem.starts_with("kopie von ") || stem.starts_with("copy of ")
}

/// Looks at what surrounds a file; remembers which folders hold a creative project.
#[derive(Default)]
struct Surroundings {
    projects: HashMap<PathBuf, bool>,
}

impl Surroundings {
    fn holds_project(&mut self, folder: &Path) -> bool {
        if let Some(answer) = self.projects.get(folder) {
            return *answer;
        }
        let answer = std::fs::read_dir(folder).is_ok_and(|entries| entries.flatten().any(|entry| CREATIVE.contains(&walk::extension(&entry.path()).as_str())));
        self.projects.insert(folder.to_path_buf(), answer);
        answer
    }

    /// Only folders below the picked one say something: one .psd lying loose in "Bilder"
    /// doesn't make all of "Bilder" a project, and a picked folder is named as the user likes.
    fn care(&mut self, file: &Path, places: &[Place]) -> Care {
        let below: Vec<&Path> = file.ancestors().skip(1).take_while(|folder| !places.iter().any(|place| place.path == *folder)).collect();
        let is_backup = below.iter().any(|folder| {
            let name = walk::file_name(folder).to_lowercase();
            BACKUP_WORDS.iter().any(|word| name.contains(word))
        });
        if is_backup {
            return Care::Backup;
        }
        // Next to the project file, or in a folder beside it ("texturen").
        if below.iter().take(2).any(|folder| self.holds_project(folder)) { Care::Project } else { Care::None }
    }
}

/// Lower is better: a library is where a file belongs, Downloads is where it passes through.
fn place_rank(path: &Path, libraries: &[Place]) -> u64 {
    match places::home_of(path, libraries).map(|place| place.id.as_str()) {
        Some("downloads") => 2,
        Some("desktop") => 1,
        _ => 0,
    }
}

/// The file to keep and why: the rules in order, until one is left. A backup only stays as
/// the kept one when all of them are backups.
fn suggest(files: &[Candidate], care: &[Care], libraries: &[Place]) -> (usize, &'static str) {
    let mut left: Vec<usize> = (0..files.len()).filter(|at| care[*at] != Care::Backup).collect();
    if left.is_empty() {
        left = (0..files.len()).collect();
    }
    if left.len() == 1 {
        return (left[0], "Die andere liegt in einer Sicherung.");
    }
    let millis = |time: Option<SystemTime>| time.and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(u64::MAX, |d| d.as_millis() as u64);
    type Rule<'a> = (&'a dyn Fn(usize) -> u64, &'static str);
    // Each gives the better file the lower number.
    let rules: [Rule; 6] = [
        (&|at| u64::from(care[at] != Care::Project), "Liegt bei einem Projekt, das sie vielleicht braucht."),
        (&|at| place_rank(&files[at].path, libraries), "Liegt schon am richtigen Platz, nicht nur auf dem Desktop oder in Downloads."),
        (&|at| u64::from(looks_copied(&walk::file_name(&files[at].path))), "Trägt den ursprünglichen Namen."),
        (&|at| u64::MAX - files[at].path.components().count() as u64, "Ist schon in einen Unterordner einsortiert."),
        (&|at| millis(files[at].created.or(files[at].modified)), "Ist die älteste, also wohl das Original."),
        (&|at| files[at].path.as_os_str().len() as u64, "Hat den kürzesten Namen."),
    ];
    let mut reason = None;
    for (rule, why) in rules {
        let best = left.iter().map(|at| rule(*at)).min().unwrap_or(0);
        let before = left.len();
        left.retain(|at| rule(*at) == best);
        if left.len() < before {
            reason.get_or_insert(why);
        }
    }
    left.sort_by(|a, b| files[*a].path.cmp(&files[*b].path));
    (left[0], reason.unwrap_or("Alle sind gleich gut, NOVA nimmt die erste."))
}

fn sorted_groups(equal: Vec<(Hash, Vec<Candidate>)>, places: &[Place], libraries: &[Place]) -> Vec<Group> {
    let mut surroundings = Surroundings::default();
    let mut groups: Vec<Group> = equal
        .into_iter()
        .map(|(hash, files)| {
            let care: Vec<Care> = files.iter().map(|file| surroundings.care(&file.path, places)).collect();
            let (keep, reason) = suggest(&files, &care, libraries);
            let mut copies: Vec<Copy> = files.into_iter().zip(care).enumerate().map(|(at, (file, care))| Copy { file, care, keep: at == keep }).collect();
            // The kept one first, the rest by name.
            copies.sort_by(|a, b| b.keep.cmp(&a.keep).then_with(|| a.file.path.cmp(&b.file.path)));
            Group { id: 0, hash, size: copies[0].file.size, copies, reason }
        })
        .collect();
    groups.sort_by(|a, b| wasted(b).cmp(&wasted(a)).then_with(|| a.copies[0].file.path.cmp(&b.copies[0].file.path)));
    for (at, group) in groups.iter_mut().enumerate() {
        group.id = at as u64;
    }
    groups
}

fn wasted(group: &Group) -> u64 {
    group.size * (group.copies.len() as u64).saturating_sub(1)
}

impl Copy {
    /// What NOVA would tick: everything but the kept one and what may be there on purpose.
    fn suggested(&self) -> bool {
        !self.keep && self.care == Care::None
    }
}

// ---------------------------------------------------------------------------
// The running search
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub groups: usize,
    /// Copies beyond the one to keep.
    pub extra: usize,
    pub bytes: u64,
}

fn found(groups: &[Group]) -> Found {
    Found { groups: groups.len(), extra: groups.iter().map(|group| group.copies.len() - 1).sum(), bytes: groups.iter().map(wasted).sum() }
}

/// Makes room for a new search; one that still runs stops. Returns the run's number.
fn begin(places: Vec<Place>, gate: Gate) -> (u64, Arc<Gate>) {
    let gate = Arc::new(gate);
    job(|job| {
        if let Some(running) = job.gate.take() {
            running.cancel();
        }
        *job = Job { run: job.run + 1, phase: Phase::Looking, gate: Some(gate.clone()), places, ..Job::default() };
        (job.run, gate.clone())
    })
}

/// The work itself, on the caller's thread. None when it was cancelled.
fn work(run: u64, gate: &Gate, places: &[Place], least: u64) -> Option<Found> {
    let _gentle = Gentle::new();
    let note = |phase: Phase, done: u64, total: u64| {
        job(|job| {
            if job.run == run {
                job.phase = phase;
                if phase == Phase::Looking {
                    job.files = done;
                } else {
                    (job.done, job.total) = (done, total);
                }
            }
        });
    };
    let roots: Vec<PathBuf> = places.iter().map(|place| place.path.clone()).collect();
    let equal = collect(&roots, least, gate, &note).and_then(|(files, cloud)| Some((find(files, gate, &note)?, cloud)));
    let groups = equal.map(|(equal, cloud)| (sorted_groups(equal, places, &places::libraries()), cloud));
    job(|job| {
        // Another search took over meanwhile: its state is the one that counts.
        if job.run != run {
            return None;
        }
        job.gate = None;
        let Some((groups, cloud)) = groups else {
            job.phase = Phase::Cancelled;
            return None;
        };
        let found = found(&groups);
        (job.phase, job.groups, job.cloud, job.finished_at) = (Phase::Done, groups, cloud, Some(crate::storage::now_millis()));
        Some(found)
    })
}

/// For the page: looks in the background, `status` says how far it is.
pub fn start(places: Vec<Place>, least: u64) {
    let (run, gate) = begin(places.clone(), Gate::for_the_user());
    std::thread::spawn(move || work(run, &gate, &places, least));
}

/// For the weekly tidy-up and NOVA AI: looks and waits for the result; `stop` ends it early.
pub fn search(places: Vec<Place>, least: u64, gate: Gate, stop: impl Fn() -> bool + Send + 'static) -> Option<Found> {
    let (run, gate) = begin(places.clone(), gate);
    let (watched, over) = (gate.clone(), Arc::new(AtomicBool::new(false)));
    let finished = over.clone();
    std::thread::spawn(move || {
        while !finished.load(Ordering::SeqCst) {
            if stop() {
                watched.cancel();
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    let result = work(run, &gate, &places, least);
    over.store(true, Ordering::SeqCst);
    result
}

pub fn cancel() {
    job(|job| {
        if let Some(gate) = &job.gate {
            gate.cancel();
        }
    });
}

/// Whether a search or a removal runs right now.
pub fn is_running() -> bool {
    job(|job| job.gate.is_some())
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileView {
    id: String,
    name: String,
    /// "Bilder › Urlaub"
    folder: String,
    modified_ms: Option<i64>,
    /// The one NOVA would keep.
    keep: bool,
    /// Ticked for the Recycle Bin when the page opens.
    suggested: bool,
    /// Why it isn't ticked although it is a copy.
    hint: Option<&'static str>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    id: String,
    /// "image", "video", "pdf" … (`finder::kind_of`).
    kind: &'static str,
    /// Per file.
    bytes: u64,
    reason: &'static str,
    files: Vec<FileView>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    phase: Phase,
    paused: bool,
    files: u64,
    done_bytes: u64,
    total_bytes: u64,
    cloud: u64,
    places: Vec<String>,
    finished_at: Option<i64>,
    /// All of it; `groups` holds the first ones.
    group_count: usize,
    extra_count: usize,
    extra_bytes: u64,
    groups: Vec<GroupView>,
}

fn view(run: u64, group: &Group, places: &[Place]) -> GroupView {
    let files = group.copies.iter().enumerate().map(|(at, copy)| FileView {
        id: format!("{run}-{}-{at}", group.id),
        name: walk::file_name(&copy.file.path),
        folder: folder_words(copy, places),
        modified_ms: copy.file.modified.and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64),
        keep: copy.keep,
        suggested: copy.suggested(),
        hint: match copy.care {
            Care::None => None,
            Care::Project => Some("Liegt bei einem Projekt und wird dort vielleicht gebraucht."),
            Care::Backup => Some("Liegt in einer Sicherung."),
        },
    });
    GroupView { id: format!("{run}-{}", group.id), kind: crate::finder::kind_of(&walk::extension(&group.copies[0].file.path)), bytes: group.size, reason: group.reason, files: files.collect() }
}

fn folder_words(copy: &Copy, places: &[Place]) -> String {
    copy.file.path.parent().map(|folder| places::describe(folder, places)).unwrap_or_default()
}

pub fn status() -> Status {
    job(|job| {
        let all = found(&job.groups);
        Status {
            phase: job.phase,
            paused: job.gate.as_ref().is_some_and(|gate| gate.is_paused()),
            files: job.files,
            done_bytes: job.done,
            total_bytes: job.total,
            cloud: job.cloud,
            places: job.places.iter().map(|place| place.name.clone()).collect(),
            finished_at: job.finished_at,
            group_count: all.groups,
            extra_count: all.extra,
            extra_bytes: all.bytes,
            groups: if job.phase == Phase::Done { job.groups.iter().take(SHOWN_GROUPS).map(|group| view(job.run, group, &job.places)).collect() } else { Vec::new() },
        }
    })
}

/// A file by the id `status` gave it.
pub fn path_of(id: &str) -> Result<PathBuf, String> {
    let (run, group, at) = parts(id)?;
    let path = job(|job| job.groups.iter().find(|known| job.run == run && known.id == group)?.copies.get(at).map(|copy| copy.file.path.clone()));
    path.ok_or_else(|| "Diese Datei kennt NOVA nicht mehr. Such am besten noch einmal.".into())
}

fn parts(id: &str) -> Result<(u64, u64, usize), String> {
    let numbers: Vec<u64> = id.split('-').filter_map(|part| part.parse().ok()).collect();
    match numbers.as_slice() {
        [run, group, at] => Ok((*run, *group, *at as usize)),
        _ => Err("Diese Datei kennt NOVA nicht.".into()),
    }
}

/// A copy NOVA would take away, for NOVA AI to name it.
pub struct Extra {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub bytes: u64,
}

pub fn suggested_copies() -> Vec<Extra> {
    job(|job| {
        let of = |group: &Group| -> Vec<Extra> {
            let extra = |(at, copy): (usize, &Copy)| Extra { id: format!("{}-{}-{at}", job.run, group.id), name: walk::file_name(&copy.file.path), folder: folder_words(copy, &job.places), bytes: group.size };
            group.copies.iter().enumerate().filter(|(_, copy)| copy.suggested()).map(extra).collect()
        };
        job.groups.iter().flat_map(of).collect()
    })
}

/// For NOVA AI: what was found, and the first groups in words.
pub fn summary(most: usize) -> (Found, Vec<String>) {
    job(|job| {
        let words = |copy: &Copy| {
            let note = if copy.keep { ", NOVA keeps this one" } else if copy.suggested() { "" } else { ", left alone on purpose" };
            format!("{} ({}{note})", walk::file_name(&copy.file.path), folder_words(copy, &job.places))
        };
        let lines = job.groups.iter().take(most).map(|group| format!("{} each: {}", crate::agent::tools::human_size(group.size as i64), group.copies.iter().map(words).collect::<Vec<_>>().join("; "))).collect();
        (found(&job.groups), lines)
    })
}

// ---------------------------------------------------------------------------
// Into the Recycle Bin
// ---------------------------------------------------------------------------

/// Something that stayed although it was chosen, and why.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Left {
    pub name: String,
    pub why: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub files: usize,
    pub bytes: u64,
    pub left: Vec<Left>,
}

/// The chosen files per group, checked: known ids, and one of each group stays.
fn chosen(job: &Job, ids: &[String]) -> Result<Vec<(Group, Vec<usize>)>, String> {
    let mut chosen: Vec<(Group, Vec<usize>)> = Vec::new();
    for id in ids {
        let (run, group, at) = parts(id)?;
        let group = job.groups.iter().find(|known| run == job.run && known.id == group && at < known.copies.len()).ok_or("Das Ergebnis ist nicht mehr aktuell. Such noch einmal.")?;
        match chosen.iter_mut().find(|(known, _)| known.id == group.id) {
            Some((_, picked)) if picked.contains(&at) => {}
            Some((_, picked)) => picked.push(at),
            None => chosen.push((group.clone(), vec![at])),
        }
    }
    if chosen.is_empty() {
        return Err("Wähl erst aus, was weg soll.".into());
    }
    if chosen.iter().any(|(group, picked)| picked.len() >= group.copies.len()) {
        return Err("Eine Datei muss immer bleiben.".into());
    }
    Ok(chosen)
}

/// Puts one path into the Recycle Bin; tests hand in their own.
type Recycle<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

/// One group: finds a file that stays and is still the same, holds on to it, and then takes
/// the picked ones away one by one, each read again right before. Returns which went.
fn remove_from(group: &Group, picked: &[usize], gate: &Gate, recycle: Recycle, read: &mut dyn FnMut(u64), removed: &mut Removed) -> Vec<usize> {
    let mut gone = Vec::new();
    let mut leave = |at: usize, why: &str| removed.left.push(Left { name: walk::file_name(&group.copies[at].file.path), why: why.to_string() });
    let mut held = None;
    for (_, copy) in group.copies.iter().enumerate().filter(|(at, _)| !picked.contains(at)) {
        // Held open, nobody can delete or change it until the others are gone.
        let Ok(mut opened) = walk::open_held(&copy.file.path) else { continue };
        let ready = opened.metadata().is_ok_and(|meta| meta.len() == group.size && !walk::in_the_cloud(walk::attributes(&meta)));
        let Some(identity) = walk::identity(&opened).filter(|_| ready) else { continue };
        if full(&mut opened, gate, read) == Some(group.hash) {
            held = Some((opened, identity));
            break;
        }
    }
    if gate.is_cancelled() {
        return gone;
    }
    let Some((_held, kept)) = held else {
        for at in picked {
            leave(*at, "Die Datei, die bleiben sollte, ist nicht mehr da oder wurde geändert.");
        }
        return gone;
    };
    for at in picked {
        let file = &group.copies[*at].file;
        // Closed again at the end of this line: Windows can't move what NOVA itself holds open.
        let now = open_unchanged(file).and_then(|mut opened| Some((walk::identity(&opened)?, full(&mut opened, gate, read)?)));
        if gate.is_cancelled() {
            break;
        }
        match now {
            Some((identity, _)) if identity == kept => leave(*at, "Das ist dieselbe Datei wie die, die bleibt."),
            Some((_, hash)) if hash == group.hash => match recycle(&file.path) {
                Ok(()) => gone.push(*at),
                Err(why) => leave(*at, &why),
            },
            Some(_) => leave(*at, "Sie wurde inzwischen geändert."),
            None if file.path.exists() => leave(*at, "Sie ist gerade in Benutzung oder wurde geändert."),
            None => leave(*at, "Sie ist schon weg."),
        }
    }
    removed.files += gone.len();
    removed.bytes += gone.len() as u64 * group.size;
    gone
}

/// Takes the chosen files away with `recycle` and keeps the list up to date.
fn remove_with(ids: &[String], gate: Gate, recycle: Recycle) -> Result<Removed, String> {
    let gate = Arc::new(gate);
    let (run, groups) = job(|job| {
        if job.gate.is_some() {
            return Err("NOVA ist hier gerade noch beschäftigt. Warte kurz.".to_string());
        }
        let groups = chosen(job, ids)?;
        job.gate = Some(gate.clone());
        job.phase = Phase::Removing;
        job.done = 0;
        job.total = groups.iter().map(|(group, picked)| group.size * (picked.len() as u64 + 1)).sum();
        Ok((job.run, groups))
    })?;
    let _gentle = Gentle::new();
    let mut removed = Removed::default();
    for (group, picked) in &groups {
        if gate.is_cancelled() {
            break;
        }
        let gone = remove_from(group, picked, &gate, recycle, &mut |bytes| job(|job| job.done += bytes), &mut removed);
        job(|job| {
            if let Some(known) = job.groups.iter_mut().find(|known| job.run == run && known.id == group.id) {
                let mut at = 0;
                known.copies.retain(|_| {
                    at += 1;
                    !gone.contains(&(at - 1))
                });
            }
        });
    }
    job(|job| {
        if job.run != run {
            return;
        }
        job.groups.retain(|group| group.copies.len() > 1);
        for group in &mut job.groups {
            // The user chose another one to keep, and some copies couldn't go.
            if !group.copies.iter().any(|copy| copy.keep) {
                group.copies[0].keep = true;
                group.reason = "Die hast du behalten.";
            }
        }
        // New numbers: an id from before this removal must never point at another file.
        job.run += 1;
        (job.gate, job.phase) = (None, Phase::Done);
    });
    Ok(removed)
}

pub fn remove(ids: &[String]) -> Result<Removed, String> {
    remove_with(ids, Gate::for_the_user(), &super::recycle::recycle)
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::{folder, write};
    use super::*;

    /// The state is one for the whole app, so the tests that use it take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn places(dir: &Path) -> Vec<Place> {
        ["pictures", "downloads", "desktop"].iter().map(|id| Place { id: (*id).into(), name: (*id).into(), path: dir.join(id), own: false }).filter(|place| place.path.is_dir()).collect()
    }

    fn equal_in(dir: &Path) -> Vec<(Hash, Vec<Candidate>)> {
        let gate = Gate::open();
        let (files, _) = collect(&[dir.to_path_buf()], 1, &gate, &|_, _, _| {}).unwrap();
        find(files, &gate, &|_, _, _| {}).unwrap()
    }

    fn bytes(seed: u8, len: usize) -> Vec<u8> {
        (0..len).map(|at| seed.wrapping_add((at / 7) as u8)).collect()
    }

    fn file(path: &str, created: u64) -> Candidate {
        Candidate { path: path.into(), size: 1, modified: None, created: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(created)) }
    }

    #[test]
    fn finds_equal_contents_and_nothing_else() {
        let dir = folder("dupes");
        let long = bytes(1, 100_000);
        write(&dir.join("pictures").join("a.jpg"), &long);
        write(&dir.join("downloads").join("a (1).jpg"), &long);
        // Same size, start and end, one byte different in the middle.
        let mut sly = long.clone();
        sly[50_000] ^= 1;
        write(&dir.join("downloads").join("b.jpg"), &sly);
        write(&dir.join("c.txt"), b"kurz");
        write(&dir.join("d.txt"), b"kurz");
        write(&dir.join("leer1.txt"), b"");
        write(&dir.join("leer2.txt"), b"");
        std::fs::hard_link(dir.join("c.txt"), dir.join("e.txt")).unwrap();
        let mut names: Vec<Vec<String>> = equal_in(&dir).iter().map(|(_, files)| files.iter().map(|f| walk::file_name(&f.path)).collect()).collect();
        names.iter_mut().for_each(|names| names.sort());
        names.sort();
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(names[0], ["a (1).jpg", "a.jpg"]);
        assert_eq!(names[1].len(), 2, "two names of one file count once: {:?}", names[1]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_big_ones_when_asked_and_stops_when_cancelled() {
        let dir = folder("least");
        write(&dir.join("a"), &bytes(1, 2000));
        write(&dir.join("b"), &bytes(1, 2000));
        let (files, _) = collect(std::slice::from_ref(&dir), 5000, &Gate::open(), &|_, _, _| {}).unwrap();
        assert!(files.is_empty());
        let gate = Gate::open();
        gate.cancel();
        assert!(collect(std::slice::from_ref(&dir), 1, &gate, &|_, _, _| {}).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn suggests_the_one_a_person_would_keep_and_says_why() {
        let library = |id: &str, path: &str| Place { id: id.into(), name: id.into(), path: path.into(), own: false };
        let libraries = [library("pictures", r"C:\u\Pictures"), library("downloads", r"C:\u\Downloads"), library("desktop", r"C:\u\Desktop")];
        let none = [Care::None, Care::None];
        let pick = |a: Candidate, b: Candidate, care: [Care; 2]| suggest(&[a, b], &care, &libraries);
        assert_eq!(pick(file(r"C:\u\Downloads\a.jpg", 1), file(r"C:\u\Pictures\a (1).jpg", 2), none).0, 1, "the library wins over the name");
        let (keep, why) = pick(file(r"C:\u\Pictures\a (1).jpg", 1), file(r"C:\u\Pictures\a.jpg", 2), none);
        assert!(keep == 1 && why.contains("ursprünglichen Namen"));
        assert_eq!(pick(file(r"C:\u\Pictures\a.jpg", 1), file(r"C:\u\Pictures\Urlaub\a.jpg", 2), none).0, 1, "sorted in");
        let (keep, why) = pick(file(r"C:\u\Pictures\b.jpg", 9), file(r"C:\u\Pictures\a.jpg", 2), none);
        assert!(keep == 1 && why.contains("älteste"));
        assert_eq!(pick(file(r"C:\u\Pictures\a.jpg", 1), file(r"C:\u\Downloads\Film\a.jpg", 2), [Care::None, Care::Project]).0, 1, "a project may need it");
        assert_eq!(pick(file(r"C:\u\Pictures\Backup\a.jpg", 1), file(r"C:\u\Downloads\a.jpg", 2), [Care::Backup, Care::None]).0, 1, "a backup is the second one");
        assert_eq!(pick(file(r"C:\u\Pictures\b.jpg", 1), file(r"C:\u\Pictures\a.jpg", 1), none).0, 1, "always the same one, whatever is equal");
    }

    #[test]
    fn knows_names_windows_and_browsers_give_copies() {
        for name in ["Foto (1).jpg", "Foto - Kopie.jpg", "Foto - Kopie (2).jpg", "Kopie von Foto.jpg", "Photo - Copy.png", "copy of x.txt"] {
            assert!(looks_copied(name), "{name}");
        }
        for name in ["Foto.jpg", "Sommer (2024).jpg", "(1).jpg", "Ausweiskopie.pdf", "Kopierer.pdf"] {
            assert!(!looks_copied(name), "{name}");
        }
    }

    #[test]
    fn leaves_backups_and_project_files_unticked() {
        let dir = folder("care");
        write(&dir.join("pictures").join("Film").join("szene.blend"), b"b");
        write(&dir.join("pictures").join("Film").join("texturen").join("holz.png"), b"holz");
        write(&dir.join("pictures").join("Backup 2024").join("holz.png"), b"holz");
        write(&dir.join("pictures").join("holz.png"), b"holz");
        write(&dir.join("downloads").join("holz.png"), b"holz");
        let places = places(&dir);
        let groups = sorted_groups(equal_in(&dir), &places, &places);
        assert_eq!(groups.len(), 1);
        let kept = &groups[0].copies[0];
        assert!(kept.keep && kept.care == Care::Project, "{groups:?}");
        assert_eq!(groups[0].copies.iter().filter(|copy| copy.suggested()).count(), 2, "not the backup: {groups:?}");
        let view = view(3, &groups[0], &places);
        assert_eq!(view.files[0].folder, "pictures › Film › texturen");
        assert!(view.files.iter().any(|file| file.hint == Some("Liegt in einer Sicherung.") && !file.suggested));
        assert!(!serde_json::to_string(&view).unwrap().contains("nova-tidyup"), "no whole paths");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn takes_away_only_what_is_still_equal_and_keeps_one() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let dir = folder("remove");
        let keep = write(&dir.join("pictures").join("a.jpg"), &bytes(1, 5000));
        let gone = write(&dir.join("downloads").join("a.jpg"), &bytes(1, 5000));
        let changed = write(&dir.join("downloads").join("a (1).jpg"), &bytes(1, 5000));
        let lone = write(&dir.join("pictures").join("z1.txt"), b"zwei");
        let lone_copy = write(&dir.join("downloads").join("z2.txt"), b"zwei");
        let found = search(places(&dir), 1, Gate::open(), || false).unwrap();
        assert_eq!((found.groups, found.extra), (2, 3));
        let status = status();
        assert_eq!((status.phase, status.group_count), (Phase::Done, 2));
        // Both lie outside the real libraries, so the names and folders decide here; pick by hand.
        let id_of = |wanted: &Path| status.groups.iter().flat_map(|group| &group.files).find(|file| path_of(&file.id).unwrap() == wanted).unwrap().id.clone();
        let ids = [id_of(&gone), id_of(&changed), id_of(&lone_copy)];
        // Everything of a group, an unknown id and nothing at all are refused before anything happens.
        let all: Vec<String> = status.groups[0].files.iter().map(|file| file.id.clone()).collect();
        let never = |_: &Path| -> Result<(), String> { panic!("nothing may go") };
        assert!(remove_with(&all, Gate::open(), &never).unwrap_err().contains("muss immer bleiben"));
        assert!(remove_with(&["9999-0-1".into()], Gate::open(), &never).is_err());
        assert!(remove_with(&[], Gate::open(), &never).is_err());
        assert!(path_of("1-2").is_err() && path_of("x").is_err());

        // Since the search: one copy was edited (same length), and one kept file is gone.
        write(&changed, &bytes(2, 5000));
        std::fs::remove_file(&lone).unwrap();
        let removed = remove_with(&ids, Gate::open(), &|path| std::fs::remove_file(path).map_err(|e| e.to_string())).unwrap();
        assert_eq!((removed.files, removed.bytes), (1, 5000));
        assert!(keep.exists() && !gone.exists() && changed.exists() && lone_copy.exists());
        assert_eq!(removed.left.len(), 2, "{:?}", removed.left);
        assert!(removed.left.iter().any(|left| left.name == "a (1).jpg" && left.why.contains("geändert")));
        assert!(removed.left.iter().any(|left| left.name == "z2.txt" && left.why.contains("bleiben sollte")));
        assert!(path_of(&ids[0]).is_err(), "old ids point nowhere afterwards");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_search_takes_over_and_a_cancelled_one_says_so() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let dir = folder("cancel");
        write(&dir.join("pictures").join("a.jpg"), b"a");
        assert_eq!(search(places(&dir), 1, Gate::open(), || false), Some(Found::default()));
        let gate = Gate::open();
        gate.cancel();
        assert_eq!(search(places(&dir), 1, gate, || false), None);
        assert_eq!(super::status().phase, Phase::Cancelled);
        assert!(!is_running());
        let (_, first) = begin(places(&dir), Gate::open());
        let (second, _) = begin(places(&dir), Gate::open());
        assert!(first.is_cancelled());
        assert_eq!(work(second, &Gate::open(), &places(&dir), 1), Some(Found::default()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
