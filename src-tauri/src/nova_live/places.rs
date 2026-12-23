//! What is asked for like an app and is none: folders, Windows' own places and settings, the
//! browser whatever it is called, and NOVA herself. "Öffne die Downloads" was a second and a half
//! at the AI, and "Öffne den Papierkorb" found nothing.

use crate::dock::find;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// By its id in `files::known_folders`.
    Folder(&'static str),
    Screenshots,
    /// One of Windows' places without a path: its link and its name.
    Shell(&'static str, &'static str),
    Desktop,
    StartMenu,
    /// The default browser.
    Browser,
    /// A page of Windows' settings: its link and its name.
    Setting(&'static str, &'static str),
    /// NOVA's window, at this page or where it was.
    Nova(Option<&'static str>),
}

impl Place {
    /// "Bilder" and "Videos" are said about a page as well: only "Öffne …" means the folder.
    pub fn is_also_a_word(self) -> bool {
        matches!(self, Place::Folder("pictures" | "videos" | "music" | "documents" | "downloads") | Place::Screenshots)
    }
}

const PLACES: &[(&[&str], Place)] = &[
    (&["downloads", "heruntergeladene dateien", "heruntergeladenen dateien"], Place::Folder("downloads")),
    (&["dokumente", "eigene dokumente", "eigenen dokumente", "eigene dateien", "eigenen dateien"], Place::Folder("documents")),
    (&["bilder", "eigene bilder", "eigenen bilder"], Place::Folder("pictures")),
    (&["videos", "eigene videos", "eigenen videos"], Place::Folder("videos")),
    (&["meine musik", "eigene musik", "eigenen musik"], Place::Folder("music")),
    (&["screenshots", "bildschirmfotos"], Place::Screenshots),
    (&["papierkorb", "mülleimer"], Place::Shell("shell:RecycleBinFolder", "Papierkorb")),
    (&["dieser pc", "diesen pc", "arbeitsplatz", "computer", "laufwerke", "festplatte", "festplatten"], Place::Shell("shell:MyComputerFolder", "Dieser PC")),
    (&["geräte manager", "gerätemanager"], Place::Shell("devmgmt.msc", "Geräte-Manager")),
    (&["desktop", "schreibtisch"], Place::Desktop),
    (&["startmenü", "windows menü", "start menü", "windows startmenü"], Place::StartMenu),
    (&["browser", "internet", "internetbrowser", "webbrowser", "web browser", "internet browser", "standardbrowser"], Place::Browser),
    (&["nova", "nova app", "nova fenster", "nova ai"], Place::Nova(None)),
    (&["nova einstellungen", "einstellungen von nova", "einstellungen in nova"], Place::Nova(Some("settings"))),
    (&["windows update", "windows updates"], Place::Setting("ms-settings:windowsupdate", "Windows Update")),
    (&["bluetooth"], Place::Setting("ms-settings:bluetooth", "Bluetooth")),
    (&["wlan", "w lan", "wifi"], Place::Setting("ms-settings:network-wifi", "WLAN")),
    (&["drucker"], Place::Setting("ms-settings:printers", "Drucker & Scanner")),
    (&["autostart"], Place::Setting("ms-settings:startupapps", "Autostart")),
];

/// Windows' own programs, should they not be in the Start menu by a name NOVA knows.
const IF_NOT_INSTALLED: &[(&[&str], Place)] = &[
    (&["explorer", "datei explorer", "dateiexplorer", "windows explorer", "dateien", "dateimanager"], Place::Shell("shell:MyComputerFolder", "Explorer")),
    (&["systemsteuerung"], Place::Shell("shell:ControlPanelFolder", "Systemsteuerung")),
    (&["einstellungen", "windows einstellungen", "systemeinstellungen", "pc einstellungen"], Place::Setting("ms-settings:", "Einstellungen")),
];

fn of(list: &[(&[&str], Place)], name: &str) -> Option<Place> {
    list.iter().find(|(names, _)| names.contains(&name)).map(|(_, place)| *place)
}

/// The place that goes by this name (lower case, without its article).
pub fn place(name: &str) -> Option<Place> {
    let name = name.trim();
    if let Some(place) = of(PLACES, name) {
        return Some(place);
    }
    // "Ordner Downloads", "Musik-Ordner", "Bilderordner": it is said that a folder is meant.
    let folder = name.strip_prefix("ordner ").or_else(|| name.strip_suffix(" ordner")).or_else(|| name.strip_suffix("ordner"));
    if let Some(folder) = folder.map(str::trim) {
        return match folder {
            "musik" => Some(Place::Folder("music")),
            "download" => Some(Place::Folder("downloads")),
            "desktop" => Some(Place::Folder("desktop")),
            "bild" | "bilder" | "foto" | "fotos" => Some(Place::Folder("pictures")),
            "video" | "videos" => Some(Place::Folder("videos")),
            "dokument" | "dokumenten" | "dokumente" => Some(Place::Folder("documents")),
            "screenshot" => Some(Place::Screenshots),
            other => of(PLACES, other).filter(|place| matches!(place, Place::Folder(_) | Place::Screenshots)),
        };
    }
    setting(name)
}

/// "Bluetooth Einstellungen", "Einstellungen für Bluetooth", "Bildschirmeinstellungen".
fn setting(name: &str) -> Option<Place> {
    let about = ["einstellungen für ", "einstellungen von ", "einstellung für ", "einstellungen zu ", "einstellungen "].iter().find_map(|start| name.strip_prefix(start)).or_else(|| name.strip_suffix("einstellungen"))?.trim();
    let about = ["die ", "das ", "den ", "der ", "dem ", "windows "].iter().find_map(|a| about.strip_prefix(a)).unwrap_or(about);
    let (link, name) = find::setting(about)?;
    Some(Place::Setting(link, name))
}

/// For a name nothing was found by.
pub fn instead(name: &str) -> Option<Place> {
    of(IF_NOT_INSTALLED, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_windows_own_places_are_known() {
        for (said, place_meant) in [
            ("downloads", Place::Folder("downloads")), ("download ordner", Place::Folder("downloads")), ("downloadordner", Place::Folder("downloads")), ("ordner downloads", Place::Folder("downloads")), ("bilderordner", Place::Folder("pictures")), ("musik ordner", Place::Folder("music")), ("dokumente", Place::Folder("documents")),
            ("desktop", Place::Desktop), ("desktop ordner", Place::Folder("desktop")), ("screenshots", Place::Screenshots), ("papierkorb", Place::Shell("shell:RecycleBinFolder", "Papierkorb")), ("startmenü", Place::StartMenu), ("internet", Place::Browser), ("nova", Place::Nova(None)),
        ] {
            assert_eq!(place(said), Some(place_meant), "{said}");
        }
        // An app of that name, a folder of the user's own, the word alone.
        for said in ["musik", "fotos", "projekte ordner", "ordner", "ordner schule", "discord", "google chrome", ""] {
            assert_eq!(place(said), None, "{said}");
        }
    }

    #[test]
    fn settings_open_at_the_page_that_was_named() {
        for (said, link) in [
            ("bluetooth einstellungen", "ms-settings:bluetooth"), ("einstellungen für bluetooth", "ms-settings:bluetooth"), ("wlan einstellungen", "ms-settings:network-wifi"), ("soundeinstellungen", "ms-settings:sound"), ("bildschirmeinstellungen", "ms-settings:display"), ("anzeigeeinstellungen", "ms-settings:display"), ("mauseinstellungen", "ms-settings:mousetouchpad"),
            ("windows update", "ms-settings:windowsupdate"), ("update einstellungen", "ms-settings:windowsupdate"), ("einstellungen für die maus", "ms-settings:mousetouchpad"), ("spracheinstellungen", "ms-settings:regionlanguage"), ("autostart einstellungen", "ms-settings:startupapps"),
        ] {
            assert!(matches!(place(said), Some(Place::Setting(found, _)) if found == link), "{said}: {:?}", place(said));
        }
        assert_eq!(place("nova einstellungen"), Some(Place::Nova(Some("settings"))));
        // The app itself, and settings of another program.
        for said in ["einstellungen", "windows einstellungen", "discord einstellungen", "einstellungen von spotify"] {
            assert_eq!(place(said), None, "{said}");
        }
    }
}
