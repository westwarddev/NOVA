//! The folders the tidy-up may look through: the user's own libraries and what they picked
//! themselves in Windows' folder dialog. The page only ever names them by id.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::storage::{self, Database};

const KEY: &str = "nova.tidy.places";
const MOST_OWN: usize = 12;
/// Windows' libraries with their German names, in the order the page shows them.
const LIBRARIES: [(&str, &str); 6] = [("desktop", "Desktop"), ("downloads", "Downloads"), ("documents", "Dokumente"), ("pictures", "Bilder"), ("videos", "Videos"), ("music", "Musik")];

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    /// Picked by the user, so it can be taken out again.
    pub own: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    pub id: String,
    pub name: String,
    pub own: bool,
}

impl From<&Place> for PlaceView {
    fn from(place: &Place) -> PlaceView {
        PlaceView { id: place.id.clone(), name: place.name.clone(), own: place.own }
    }
}

fn resolved(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok().map(|path| PathBuf::from(crate::files::plain_path(&path)))
}

pub fn libraries() -> Vec<Place> {
    let folders = crate::files::known_folders();
    LIBRARIES
        .iter()
        .filter_map(|(id, name)| {
            let folder = folders.iter().find(|folder| folder.id == *id)?;
            Some(Place { id: (*id).to_string(), name: (*name).to_string(), path: resolved(Path::new(&folder.path))?, own: false })
        })
        .collect()
}

fn own_paths(db: &Database) -> Vec<PathBuf> {
    db.with(|c| storage::kv_get(c, KEY)).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn own_place(path: PathBuf) -> Place {
    let name = path.file_name().map_or_else(|| format!("Laufwerk {}", path.display().to_string().trim_end_matches('\\')), |n| n.to_string_lossy().into_owned());
    Place { id: crate::apps::stable_id("place", &path.to_string_lossy()), name, path, own: true }
}

/// Everything the user can tick, as it exists right now.
pub fn all(db: &Database) -> Vec<Place> {
    let mut places = libraries();
    places.extend(own_paths(db).into_iter().filter(|path| path.is_dir()).map(own_place));
    places
}

pub fn views(db: &Database) -> Vec<PlaceView> {
    all(db).iter().map(PlaceView::from).collect()
}

/// The places with these ids; an id nobody handed out is refused. A folder inside another
/// picked one is left out, so nothing is looked at twice.
pub fn by_ids(db: &Database, ids: &[String]) -> Result<Vec<Place>, String> {
    let all = all(db);
    let mut picked = Vec::new();
    for id in ids {
        let place = all.iter().find(|place| place.id == *id).ok_or("Diesen Ordner gibt es nicht mehr.")?;
        if !picked.contains(place) {
            picked.push(place.clone());
        }
    }
    if picked.is_empty() {
        return Err("Wähl mindestens einen Ordner aus.".into());
    }
    Ok(outermost(picked))
}

fn outermost(places: Vec<Place>) -> Vec<Place> {
    places.iter().enumerate().filter(|(at, place)| !places.iter().enumerate().any(|(other_at, other)| other_at != *at && inside(&place.path, &other.path) && (place.path != other.path || other_at < *at))).map(|(_, place)| place.clone()).collect()
}

/// Whether `path` is `folder` or lies in it; Windows doesn't care about upper and lower case.
pub fn inside(path: &Path, folder: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(folder))
}

/// The user's own pick, checked: not Windows, not a whole system drive, not a network drive
/// (those have no Recycle Bin).
fn checked(path: &Path) -> Result<PathBuf, String> {
    if super::walk::is_network(path) {
        return Err("Netzlaufwerke haben keinen Papierkorb, darum lässt NOVA sie aus.".into());
    }
    let path = resolved(path).filter(|path| path.is_dir()).ok_or("Diesen Ordner gibt es nicht.")?;
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_lowercase();
    let is_system_drive = path.parent().is_none() && path.to_string_lossy().to_lowercase().starts_with(&system_drive);
    if is_system_drive || crate::agent::tools::is_system_place(&path) {
        return Err("Da liegen Windows und deine Programme. Such dir einen eigenen Ordner aus.".into());
    }
    Ok(path)
}

pub fn add(db: &Database, path: &Path) -> Result<Place, String> {
    let path = checked(path)?;
    if let Some(known) = all(db).into_iter().find(|place| place.path.to_string_lossy().eq_ignore_ascii_case(&path.to_string_lossy())) {
        return Ok(known);
    }
    let mut own = own_paths(db);
    if own.len() >= MOST_OWN {
        return Err(format!("Mehr als {MOST_OWN} eigene Ordner merkt sich NOVA nicht. Nimm erst einen heraus."));
    }
    own.push(path.clone());
    save(db, &own)?;
    Ok(own_place(path))
}

pub fn remove(db: &Database, id: &str) -> Result<(), String> {
    let left: Vec<PathBuf> = own_paths(db).into_iter().filter(|path| own_place(path.clone()).id != id).collect();
    save(db, &left)
}

fn save(db: &Database, own: &[PathBuf]) -> Result<(), String> {
    let raw = serde_json::to_string(own).map_err(|e| e.to_string())?;
    db.with(|c| storage::kv_set(c, KEY, &raw))
}

/// The place a path lies in; the inner one when they are nested.
pub fn home_of<'a>(path: &Path, places: &'a [Place]) -> Option<&'a Place> {
    places.iter().filter(|place| inside(path, &place.path)).max_by_key(|place| place.path.as_os_str().len())
}

/// Where a file lies, in the user's words: "Bilder › Urlaub › 2024".
pub fn describe(folder: &Path, places: &[Place]) -> String {
    let Some(place) = home_of(folder, places) else { return crate::files::plain_path(folder) };
    let depth = place.path.components().count();
    let mut words = vec![place.name.clone()];
    words.extend(folder.components().skip(depth).map(|part| part.as_os_str().to_string_lossy().into_owned()));
    words.join(" › ")
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::folder;
    use super::*;

    fn place(path: &str) -> Place {
        Place { id: path.into(), name: path.into(), path: path.into(), own: true }
    }

    #[test]
    fn a_folder_inside_another_is_looked_at_once() {
        let left = outermost(vec![place(r"C:\a"), place(r"C:\A\b"), place(r"C:\ab"), place(r"c:\a")]);
        assert_eq!(left.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), [r"C:\a", r"C:\ab"]);
    }

    #[test]
    fn own_folders_are_kept_once_and_can_go_again() {
        let db = Database::in_memory_for_tests();
        // Under AppData, where nobody may tidy: refused by the real check.
        let dir = folder("places");
        assert!(add(&db, &dir).unwrap_err().contains("eigenen Ordner"));
        assert!(checked(Path::new(r"C:\Windows")).is_err());
        assert!(checked(Path::new(r"C:\")).is_err());
        assert!(checked(Path::new(r"\\server\share")).unwrap_err().contains("Papierkorb"));
        save(&db, std::slice::from_ref(&dir)).unwrap();
        let own = all(&db).into_iter().find(|place| place.own).unwrap();
        assert_eq!(own.path, dir);
        assert_eq!(by_ids(&db, std::slice::from_ref(&own.id)).unwrap(), vec![own.clone()]);
        assert!(by_ids(&db, &["place-erfunden".into()]).is_err());
        assert!(by_ids(&db, &[]).is_err());
        remove(&db, &own.id).unwrap();
        assert!(!all(&db).iter().any(|place| place.own));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_where_something_lies_without_the_whole_path() {
        let places = [Place { id: "pictures".into(), name: "Bilder".into(), path: r"C:\Users\x\Pictures".into(), own: false }];
        assert_eq!(describe(Path::new(r"C:\Users\x\Pictures\Urlaub\2024"), &places), "Bilder › Urlaub › 2024");
        assert_eq!(describe(Path::new(r"C:\Users\x\pictures"), &places), "Bilder");
        assert_eq!(describe(Path::new(r"D:\x"), &places), r"D:\x");
    }
}
