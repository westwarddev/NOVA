//! Speicherplatz: what takes the space, folder by folder. Only looks, and only at what the
//! listing of a folder says anyway, so no file is ever opened and nothing is downloaded from
//! the cloud. Several threads read the folders; the result stays in memory while it is used
//! and the page walks through it by id.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::places::{self, Place};
use super::walk::{self, Gate};
use crate::storage::Database;

/// Smaller folders and files are only counted into the one above them.
const WORTH_SHOWING: u64 = 1024 * 1024;
const MOST_ENTRIES: usize = 40;
const MOST_FILES_PER_FOLDER: usize = 40;
const MOST_BIGGEST: usize = 60;
const MOST_WORKERS: usize = 4;
/// A whole drive is a few dozen megabytes of names: let go after a while without a look.
const FORGET_AFTER: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Default)]
struct Node {
    name: String,
    parent: Option<u32>,
    /// With everything below.
    bytes: u64,
    files: u64,
    children: Vec<u32>,
    /// The biggest files directly in it.
    biggest: Vec<(String, u64)>,
}

#[derive(Debug, Clone, Default)]
struct Tree {
    root: PathBuf,
    nodes: Vec<Node>,
    /// Folders Windows didn't let NOVA look into.
    closed: u64,
    cloud: u64,
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

struct Queue {
    folders: Vec<(PathBuf, u32)>,
    /// Workers with a folder in hand: it may still bring new ones.
    busy: usize,
    stopped: bool,
}

fn keep_biggest(files: &mut Vec<(String, u64)>, most: usize) {
    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    files.truncate(most);
}

/// Reads `root` and everything below it. None when it was cancelled.
fn read(root: &Path, gate: &Gate, workers: usize, progress: &(dyn Fn(u64, u64) + Sync)) -> Option<Tree> {
    let tree = Mutex::new(Tree { root: root.to_path_buf(), nodes: vec![Node { name: walk::file_name(root), ..Node::default() }], ..Tree::default() });
    let queue = Mutex::new(Queue { folders: vec![(root.to_path_buf(), 0)], busy: 0, stopped: false });
    let signal = Condvar::new();
    let seen = Mutex::new((0u64, 0u64));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((folder, id)) = next(&queue, &signal) {
                    let going = gate.pass();
                    let below = if going { read_folder(&folder, id, &tree, &seen, progress) } else { Vec::new() };
                    let mut queue = queue.lock().unwrap_or_else(|p| p.into_inner());
                    queue.busy -= 1;
                    queue.stopped |= !going;
                    queue.folders.extend(below);
                    drop(queue);
                    signal.notify_all();
                }
            });
        }
    });
    if gate.is_cancelled() {
        return None;
    }
    let mut tree = tree.into_inner().unwrap_or_else(|p| p.into_inner());
    add_up(&mut tree.nodes);
    Some(tree)
}

/// The next folder, or None when there is nothing left to come.
fn next(queue: &Mutex<Queue>, signal: &Condvar) -> Option<(PathBuf, u32)> {
    let mut queue = queue.lock().unwrap_or_else(|p| p.into_inner());
    loop {
        if queue.stopped {
            return None;
        }
        // The last one found first: that goes deep quickly and keeps the list short.
        if let Some(folder) = queue.folders.pop() {
            queue.busy += 1;
            return Some(folder);
        }
        if queue.busy == 0 {
            return None;
        }
        queue = signal.wait(queue).unwrap_or_else(|p| p.into_inner());
    }
}

fn read_folder(folder: &Path, id: u32, tree: &Mutex<Tree>, seen: &Mutex<(u64, u64)>, progress: &(dyn Fn(u64, u64) + Sync)) -> Vec<(PathBuf, u32)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        tree.lock().unwrap_or_else(|p| p.into_inner()).closed += 1;
        return Vec::new();
    };
    let (mut bytes, mut files, mut cloud) = (0u64, 0u64, 0u64);
    let mut biggest: Vec<(String, u64)> = Vec::new();
    let mut folders: Vec<(PathBuf, String)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        // A link's target is counted where it really lies.
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if meta.is_dir() {
            folders.push((entry.path(), name));
            continue;
        }
        files += 1;
        if walk::in_the_cloud(walk::attributes(&meta)) {
            cloud += 1;
            continue;
        }
        bytes += meta.len();
        if meta.len() >= WORTH_SHOWING {
            biggest.push((name, meta.len()));
            if biggest.len() > MOST_FILES_PER_FOLDER * 4 {
                keep_biggest(&mut biggest, MOST_FILES_PER_FOLDER);
            }
        }
    }
    keep_biggest(&mut biggest, MOST_FILES_PER_FOLDER);
    let mut tree = tree.lock().unwrap_or_else(|p| p.into_inner());
    tree.cloud += cloud;
    let node = &mut tree.nodes[id as usize];
    (node.bytes, node.files, node.biggest) = (bytes, files, biggest);
    let below = folders
        .into_iter()
        .map(|(path, name)| {
            let child = tree.nodes.len() as u32;
            tree.nodes.push(Node { name, parent: Some(id), ..Node::default() });
            tree.nodes[id as usize].children.push(child);
            (path, child)
        })
        .collect();
    drop(tree);
    let (all_files, all_bytes) = {
        let mut seen = seen.lock().unwrap_or_else(|p| p.into_inner());
        *seen = (seen.0 + files, seen.1 + bytes);
        *seen
    };
    progress(all_files, all_bytes);
    below
}

/// Every folder gets what lies below it; a child always comes after its parent in the list.
fn add_up(nodes: &mut [Node]) {
    for at in (1..nodes.len()).rev() {
        let (bytes, files) = (nodes[at].bytes, nodes[at].files);
        if let Some(parent) = nodes[at].parent {
            nodes[parent as usize].bytes += bytes;
            nodes[parent as usize].files += files;
        }
    }
    let sizes: Vec<u64> = nodes.iter().map(|node| node.bytes).collect();
    for node in nodes.iter_mut() {
        node.children.retain(|child| sizes[*child as usize] >= WORTH_SHOWING);
        node.children.sort_by_key(|child| std::cmp::Reverse(sizes[*child as usize]));
        // Nothing to show in it: its names needn't stay in memory.
        if node.bytes < WORTH_SHOWING {
            node.name = String::new();
            node.biggest = Vec::new();
            node.children = Vec::new();
        }
        node.children.shrink_to_fit();
    }
}

impl Tree {
    fn path(&self, id: u32) -> Option<PathBuf> {
        let mut names = Vec::new();
        let mut at = self.nodes.get(id as usize)?;
        while let Some(parent) = at.parent {
            if at.name.is_empty() {
                return None;
            }
            names.push(at.name.as_str());
            at = &self.nodes[parent as usize];
        }
        Some(names.iter().rev().fold(self.root.clone(), |path, name| path.join(name)))
    }

    fn biggest_files(&self, most: usize) -> Vec<(u32, usize, u64)> {
        let mut all: Vec<(u32, usize, u64)> = self.nodes.iter().enumerate().flat_map(|(id, node)| node.biggest.iter().enumerate().map(move |(at, (_, bytes))| (id as u32, at, *bytes))).collect();
        all.sort_by_key(|(id, at, bytes)| (std::cmp::Reverse(*bytes), *id, *at));
        all.truncate(most);
        all
    }
}

// ---------------------------------------------------------------------------
// What the page sees
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Looking,
    Done,
    Cancelled,
}

#[derive(Default)]
struct Job {
    run: u64,
    phase: Phase,
    gate: Option<Arc<Gate>>,
    files: u64,
    bytes: u64,
    root: Option<(String, String)>,
    /// What the drive itself says is in use; only for a whole drive.
    used: Option<u64>,
    tree: Option<Arc<Tree>>,
    looked_at: Option<Instant>,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

fn job<T>(work: impl FnOnce(&mut Job) -> T) -> T {
    let mut guard = JOB.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work(guard.get_or_insert_with(Job::default))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    /// "drive-c"
    id: String,
    /// "Windows (C:)"
    name: String,
    total_bytes: u64,
    free_bytes: u64,
    #[serde(skip)]
    path: PathBuf,
}

/// The drives built into this PC; a network drive's space isn't this PC's to tidy.
pub fn drives() -> Vec<Drive> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else { return Vec::new() };
    let mut drives: Vec<Drive> = (&disks)
        .into_iter()
        .filter_map(|disk| {
            let path = disk.mount_point().to_path_buf();
            let letter = path.to_string_lossy().chars().next().filter(char::is_ascii_alphabetic)?.to_ascii_uppercase();
            if disk.total_space() == 0 || walk::is_network(&path) {
                return None;
            }
            let label = disk.name().to_string_lossy().trim().to_string();
            let label = if label.is_empty() { "Laufwerk".to_string() } else { label };
            Some(Drive { id: format!("drive-{}", letter.to_ascii_lowercase()), name: format!("{label} ({letter}:)"), total_bytes: disk.total_space(), free_bytes: disk.available_space(), path })
        })
        .collect();
    drives.sort_by(|a, b| a.id.cmp(&b.id));
    drives.dedup_by(|a, b| a.id == b.id);
    drives
}

/// A drive or one of the user's places by its id: (id, name, path, bytes in use on a drive).
fn root_for(db: &Database, id: &str) -> Result<(String, String, PathBuf, Option<u64>), String> {
    if let Some(drive) = drives().into_iter().find(|drive| drive.id == id) {
        return Ok((drive.id, drive.name, drive.path, Some(drive.total_bytes.saturating_sub(drive.free_bytes))));
    }
    let place = places::all(db).into_iter().find(|place| place.id == id).ok_or("Diesen Ordner gibt es nicht mehr.")?;
    Ok((place.id, place.name, place.path, None))
}

/// Looks through a drive or a place in the background.
pub fn start(db: &Database, id: &str) -> Result<(), String> {
    let (run, gate, path) = begin(root_for(db, id)?, Gate::for_the_user());
    std::thread::spawn(move || work(run, &gate, &path));
    Ok(())
}

fn begin((id, name, path, used): (String, String, PathBuf, Option<u64>), gate: Gate) -> (u64, Arc<Gate>, PathBuf) {
    let gate = Arc::new(gate);
    job(|job| {
        if let Some(running) = job.gate.take() {
            running.cancel();
        }
        *job = Job { run: job.run + 1, phase: Phase::Looking, gate: Some(gate.clone()), root: Some((id, name)), used, looked_at: Some(Instant::now()), ..Job::default() };
        (job.run, gate.clone(), path)
    })
}

/// Reads everything, on the caller's thread and a few more. False when it was cancelled.
fn work(run: u64, gate: &Gate, path: &Path) -> bool {
    // Half the processor at most: the rest is the user's.
    let workers = (std::thread::available_parallelism().map_or(2, usize::from) / 2).clamp(1, MOST_WORKERS);
    let tree = read(path, gate, workers, &|files, bytes| {
        job(|job| {
            if job.run == run {
                (job.files, job.bytes) = (files, bytes);
            }
        });
    });
    job(|job| {
        if job.run != run {
            return false;
        }
        job.gate = None;
        job.phase = if tree.is_some() { Phase::Done } else { Phase::Cancelled };
        job.looked_at = Some(Instant::now());
        job.tree = tree.map(Arc::new);
        job.tree.is_some()
    })
}

pub fn is_running() -> bool {
    job(|job| job.gate.is_some())
}

pub fn cancel() {
    job(|job| {
        if let Some(gate) = &job.gate {
            gate.cancel();
        }
    });
}

/// Gives the memory back when nobody looked for a while.
pub fn forget_when_idle() {
    job(|job| {
        if job.gate.is_none() && job.tree.is_some() && job.looked_at.is_none_or(|at| at.elapsed() >= FORGET_AFTER) {
            *job = Job { run: job.run + 1, ..Job::default() };
        }
    });
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    phase: Phase,
    paused: bool,
    files: u64,
    bytes: u64,
    /// What was looked at: its id and name.
    root: Option<String>,
    root_name: Option<String>,
    used_bytes: Option<u64>,
}

pub fn status() -> Status {
    job(|job| Status {
        phase: job.phase,
        paused: job.gate.as_ref().is_some_and(|gate| gate.is_paused()),
        files: job.files,
        bytes: job.bytes,
        root: job.root.as_ref().map(|(id, _)| id.clone()),
        root_name: job.root.as_ref().map(|(_, name)| name.clone()),
        used_bytes: job.used,
    })
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// "12-5" a folder, "12-5-0" a file in it; none for what is too small to list.
    id: Option<String>,
    name: String,
    /// "folder", "rest", or a file's kind.
    kind: &'static str,
    bytes: u64,
    files: u64,
    /// The folder a file lies in, only in the list of the biggest files.
    folder: Option<String>,
    /// Which part of NOVA can free it: "temp", "recycle_bin", "duplicates" …
    action: Option<&'static str>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Crumb {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    id: String,
    name: String,
    bytes: u64,
    files: u64,
    /// From the top down to this folder.
    trail: Vec<Crumb>,
    entries: Vec<Entry>,
    /// The biggest files anywhere, only for the top folder.
    biggest: Vec<Entry>,
    action: Option<&'static str>,
    /// Folders Windows keeps closed, and files that lie only in the cloud.
    closed: u64,
    cloud: u64,
}

/// What NOVA can do about a folder, where that is safe. Nothing here is done by this view.
fn action_for(path: &Path, libraries: &[Place]) -> Option<&'static str> {
    let same = |other: Option<PathBuf>| other.is_some_and(|other| crate::files::plain_path(&other).trim_end_matches('\\').eq_ignore_ascii_case(path.to_string_lossy().trim_end_matches('\\')));
    if same(std::env::temp_dir().canonicalize().ok()) {
        return Some("temp");
    }
    if same(std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("Temp"))) {
        return Some("windows_temp");
    }
    if same(std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("CrashDumps"))) {
        return Some("crash_dumps");
    }
    if path.parent().is_some_and(|parent| parent.parent().is_none()) && walk::file_name(path).eq_ignore_ascii_case("$recycle.bin") {
        return Some("recycle_bin");
    }
    match libraries.iter().find(|place| same(Some(place.path.clone()))).map(|place| place.id.as_str())? {
        "desktop" => Some("desktop"),
        "downloads" => Some("downloads"),
        _ => Some("duplicates"),
    }
}

/// A German name for the folders Windows itself calls by English ones.
fn shown_name(name: &str, path: &Path, libraries: &[Place]) -> String {
    if let Some(place) = libraries.iter().find(|place| path == place.path) {
        return place.name.clone();
    }
    if path.parent().is_some_and(|parent| parent.parent().is_none()) {
        match name.to_lowercase().as_str() {
            "program files" => return "Programme".into(),
            "program files (x86)" => return "Programme (x86)".into(),
            "programdata" => return "Programmdaten".into(),
            "users" => return "Benutzer".into(),
            "$recycle.bin" => return "Papierkorb".into(),
            _ => {}
        }
    }
    name.to_string()
}

fn current() -> Result<(u64, Arc<Tree>, String), String> {
    job(|job| {
        job.looked_at = Some(Instant::now());
        Some((job.run, job.tree.clone()?, job.root.as_ref()?.1.clone()))
    })
    .ok_or_else(|| "Das Ergebnis ist nicht mehr da. Schau noch einmal nach.".into())
}

fn parts(id: &str, run: u64) -> Result<(u32, Option<usize>), String> {
    let numbers: Vec<u64> = id.split('-').filter_map(|part| part.parse().ok()).collect();
    match numbers.as_slice() {
        [known, node] if *known == run => Ok((*node as u32, None)),
        [known, node, file] if *known == run => Ok((*node as u32, Some(*file as usize))),
        _ => Err("Das Ergebnis ist nicht mehr aktuell. Schau noch einmal nach.".into()),
    }
}

/// One folder of the result; without an id the top one.
pub fn folder(id: Option<&str>) -> Result<Folder, String> {
    let (run, tree, root_name) = current()?;
    let node_id = match id {
        Some(id) => parts(id, run)?.0,
        None => 0,
    };
    let path = tree.path(node_id).ok_or("Diesen Ordner kennt NOVA nicht.")?;
    let node = &tree.nodes[node_id as usize];
    let libraries = places::libraries();
    let name_of = |id: u32| if id == 0 { root_name.clone() } else { tree.path(id).map(|path| shown_name(&tree.nodes[id as usize].name, &path, &libraries)).unwrap_or_default() };
    let mut entries: Vec<Entry> = node
        .children
        .iter()
        .map(|child| {
            let below = &tree.nodes[*child as usize];
            Entry { id: Some(format!("{run}-{child}")), name: name_of(*child), kind: "folder", bytes: below.bytes, files: below.files, folder: None, action: action_for(&path.join(&below.name), &libraries) }
        })
        .collect();
    let file = |node_id: u32, at: usize, folder: Option<String>| {
        let (name, bytes) = &tree.nodes[node_id as usize].biggest[at];
        Entry { id: Some(format!("{run}-{node_id}-{at}")), name: name.clone(), kind: crate::finder::kind_of(&walk::extension(Path::new(name))), bytes: *bytes, files: 1, folder, action: None }
    };
    entries.extend((0..node.biggest.len()).map(|at| file(node_id, at, None)));
    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    entries.truncate(MOST_ENTRIES);
    let listed: (u64, u64) = entries.iter().fold((0, 0), |sum, entry| (sum.0 + entry.bytes, sum.1 + entry.files));
    if node.bytes > listed.0 {
        entries.push(Entry { id: None, name: "Viele kleine Dateien".into(), kind: "rest", bytes: node.bytes - listed.0, files: node.files.saturating_sub(listed.1), folder: None, action: None });
    }
    let mut trail = Vec::new();
    let mut at = Some(node_id);
    while let Some(id) = at {
        trail.push(Crumb { id: format!("{run}-{id}"), name: name_of(id) });
        at = tree.nodes[id as usize].parent;
    }
    trail.reverse();
    let biggest = if node_id == 0 {
        let top = [Place { id: String::new(), name: root_name.clone(), path: tree.root.clone(), own: false }];
        tree.biggest_files(MOST_BIGGEST).into_iter().map(|(node, at, _)| file(node, at, tree.path(node).map(|path| places::describe(&path, if libraries.iter().any(|place| places::inside(&path, &place.path)) { &libraries } else { &top })))).collect()
    } else {
        Vec::new()
    };
    Ok(Folder { id: format!("{run}-{node_id}"), name: name_of(node_id), bytes: node.bytes, files: node.files, trail, entries, biggest, action: action_for(&path, &libraries), closed: tree.closed, cloud: tree.cloud })
}

/// A folder or file by the id `folder` gave it.
pub fn path_of(id: &str) -> Result<PathBuf, String> {
    let (run, tree, _) = current()?;
    let (node, file) = parts(id, run)?;
    let folder = tree.path(node).ok_or("Diesen Ordner kennt NOVA nicht.")?;
    match file {
        None => Ok(folder),
        Some(at) => tree.nodes[node as usize].biggest.get(at).map(|(name, _)| folder.join(name)).ok_or_else(|| "Diese Datei kennt NOVA nicht.".into()),
    }
}

/// For NOVA AI: the biggest folders two levels deep and the biggest files, in lines.
pub fn summary() -> Result<(u64, Vec<String>, Vec<String>), String> {
    let top = folder(None)?;
    let size = |bytes: u64| crate::agent::tools::human_size(bytes as i64);
    let mut folders = Vec::new();
    for entry in top.entries.iter().filter(|entry| entry.kind == "folder").take(8) {
        let below = folder(entry.id.as_deref())?;
        let inner: Vec<String> = below.entries.iter().filter(|entry| entry.kind != "rest").take(3).map(|entry| format!("{} {}", entry.name, size(entry.bytes))).collect();
        folders.push(format!("{}: {}{}", entry.name, size(entry.bytes), if inner.is_empty() { String::new() } else { format!(" (mostly {})", inner.join(", ")) }));
    }
    let files = top.biggest.iter().take(10).map(|entry| format!("{}: {} in {}", entry.name, size(entry.bytes), entry.folder.clone().unwrap_or_default())).collect();
    Ok((top.bytes, folders, files))
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::{folder as test_folder, write};
    use super::*;

    const MB: usize = 1024 * 1024;
    /// The result is one for the whole app, so the tests that use it take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn sample(name: &str) -> PathBuf {
        let dir = test_folder(name);
        write(&dir.join("gross.mp4"), &vec![0; 3 * MB]);
        write(&dir.join("klein.txt"), b"klein");
        write(&dir.join("Spiele").join("A").join("daten.pak"), &vec![0; 4 * MB]);
        write(&dir.join("Spiele").join("B").join("daten.pak"), &vec![0; 2 * MB]);
        write(&dir.join("Wenig").join("winzig.txt"), b"winzig");
        dir
    }

    fn looked(dir: &Path) {
        let (run, gate, path) = begin(("place-x".into(), "Test".into(), dir.to_path_buf(), None), Gate::open());
        assert!(work(run, &gate, &path));
    }

    #[test]
    fn adds_up_every_folder_whatever_the_number_of_threads() {
        let dir = sample("space-sum");
        for workers in [1, 4] {
            let tree = read(&dir, &Gate::open(), workers, &|_, _| {}).unwrap();
            assert_eq!(tree.nodes[0].bytes, 9 * MB as u64 + 11, "{workers}");
            assert_eq!(tree.nodes[0].files, 5);
            let games = &tree.nodes[tree.nodes[0].children[0] as usize];
            assert_eq!((games.name.as_str(), games.bytes, games.children.len()), ("Spiele", 6 * MB as u64, 2));
            assert_eq!(tree.nodes[0].children.len(), 1, "a tiny folder isn't listed");
        }
        let gate = Gate::open();
        gate.cancel();
        assert!(read(&dir, &gate, 4, &|_, _| {}).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_page_walks_down_by_id_and_never_gets_a_path() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let dir = sample("space-view");
        looked(&dir);
        let top = folder(None).unwrap();
        assert_eq!((top.name.as_str(), top.trail.len()), ("Test", 1));
        assert_eq!(top.entries.iter().map(|entry| (entry.name.as_str(), entry.kind)).collect::<Vec<_>>(), [("Spiele", "folder"), ("gross.mp4", "video"), ("Viele kleine Dateien", "rest")]);
        assert_eq!(top.entries.iter().map(|entry| entry.bytes).sum::<u64>(), top.bytes, "the parts are the whole");
        assert_eq!(top.biggest[0].name, "daten.pak");
        assert_eq!(top.biggest[0].folder.as_deref(), Some("Test › Spiele › A"));
        let games = folder(top.entries[0].id.as_deref()).unwrap();
        assert_eq!(games.trail.iter().map(|crumb| crumb.name.as_str()).collect::<Vec<_>>(), ["Test", "Spiele"]);
        assert_eq!(games.entries[0].name, "A");
        assert_eq!(path_of(games.entries[0].id.as_deref().unwrap()).unwrap(), dir.join("Spiele").join("A"));
        assert_eq!(path_of(top.biggest[0].id.as_deref().unwrap()).unwrap(), dir.join("Spiele").join("A").join("daten.pak"));
        assert!(!serde_json::to_string(&top).unwrap().contains("nova-tidyup"));
        assert!(folder(Some("0-0")).is_err() && folder(Some("quatsch")).is_err());
        let run = top.id.split('-').next().unwrap();
        assert!(path_of(&format!("{run}-99999")).is_err() && path_of(&format!("{run}-0-999")).is_err());
        let (bytes, folders, files) = summary().unwrap();
        assert_eq!(bytes, top.bytes);
        assert!(folders[0].starts_with("Spiele: 6,0 MB (mostly A 4,0 MB") && files[0].starts_with("daten.pak: 4,0 MB"), "{folders:?} {files:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cancelled_look_says_so_and_an_old_one_is_let_go() {
        let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
        let dir = sample("space-cancel");
        let (run, gate, path) = begin(("place-x".into(), "Test".into(), dir.clone(), None), Gate::open());
        cancel();
        assert!(!work(run, &gate, &path));
        assert_eq!(status().phase, Phase::Cancelled);
        assert!(folder(None).is_err());
        looked(&dir);
        forget_when_idle();
        assert!(folder(None).is_ok(), "just looked at");
        job(|job| job.looked_at = Instant::now().checked_sub(FORGET_AFTER * 2));
        if job(|job| job.looked_at.is_some()) {
            forget_when_idle();
            assert_eq!(status().phase, Phase::Idle);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn knows_what_it_can_tidy_itself() {
        let libraries = [Place { id: "pictures".into(), name: "Bilder".into(), path: r"C:\Users\x\Pictures".into(), own: false }, Place { id: "downloads".into(), name: "Downloads".into(), path: r"C:\Users\x\Downloads".into(), own: false }];
        let action = |path: &str| action_for(Path::new(path), &libraries);
        assert_eq!(action(r"C:\$Recycle.Bin"), Some("recycle_bin"));
        assert_eq!(action(r"C:\Users\x\$Recycle.Bin"), None);
        assert_eq!(action(r"c:\users\x\pictures"), Some("duplicates"));
        assert_eq!(action(r"C:\Users\x\Downloads"), Some("downloads"));
        assert_eq!(action(r"C:\Windows\System32"), None);
        #[cfg(windows)]
        assert_eq!(action(&format!("{}\\Temp", std::env::var("SystemRoot").unwrap())), Some("windows_temp"));
        assert_eq!(shown_name("Program Files", Path::new(r"C:\Program Files"), &libraries), "Programme");
        assert_eq!(shown_name("Program Files", Path::new(r"C:\x\Program Files"), &libraries), "Program Files");
        assert_eq!(shown_name("Pictures", Path::new(r"C:\Users\x\Pictures"), &libraries), "Bilder");
    }

    #[test]
    fn finds_this_pcs_drives() {
        let drives = drives();
        #[cfg(windows)]
        assert!(drives.iter().any(|drive| drive.id == "drive-c" && drive.name.ends_with("(C:)") && drive.total_bytes > drive.free_bytes), "{drives:?}");
        let _ = drives;
    }

    /// Reads one of the user's libraries and prints how long that took; numbers only.
    /// `cargo test --release --lib tidyup::space::tests::how_fast -- --ignored --nocapture`
    #[test]
    #[ignore = "reads a real folder, only for timing"]
    fn how_fast() {
        // One folder only: a whole drive takes a minute of the user's disk.
        let path = places::libraries().into_iter().find(|place| place.id == "documents").unwrap().path;
        let started = Instant::now();
        let tree = read(&path, &Gate::open(), 4, &|_, _| {}).unwrap();
        println!("{} files, {} folders, {} bytes, {} closed, {} in the cloud, {:?}", tree.nodes[0].files, tree.nodes.len(), tree.nodes[0].bytes, tree.closed, tree.cloud, started.elapsed());
    }
}
