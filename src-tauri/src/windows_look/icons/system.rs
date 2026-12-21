//! Windows' own icons on the desktop: Recycle Bin, This PC and their kind. Windows keeps their
//! pictures per account, at the very place its own "Desktopsymboleinstellungen" writes them to.
//!
//! The Recycle Bin has two pictures, and Windows copies the one that fits into a third value
//! whenever the bin fills or empties. NOVA tiles both and keeps track of which one that is.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER};

use super::picture::Picture;
use super::reg::{self, Text};
use super::source;

#[derive(Debug)]
pub struct SystemIcon {
    /// Windows' name for it.
    pub class: &'static str,
    pub name: &'static str,
    /// Where its picture is when nothing is set for the account.
    default: &'static str,
}

const BIN: &str = "{645FF040-5081-101B-9F08-00AA002F954E}";

pub const ALL: [SystemIcon; 5] = [
    SystemIcon { class: BIN, name: "Papierkorb", default: r"%SystemRoot%\System32\imageres.dll,-55" },
    SystemIcon { class: "{20D04FE0-3AEA-1069-A2D8-08002B30309D}", name: "Dieser PC", default: r"%SystemRoot%\System32\imageres.dll,-109" },
    SystemIcon { class: "{59031A47-3F72-44A7-89C5-5595FE6B30EE}", name: "Deine Dateien", default: r"%SystemRoot%\System32\imageres.dll,-123" },
    SystemIcon { class: "{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}", name: "Netzwerk", default: r"%SystemRoot%\System32\imageres.dll,-25" },
    SystemIcon { class: "{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}", name: "Systemsteuerung", default: r"%SystemRoot%\System32\imageres.dll,-27" },
];

/// The two states of the bin by their value's name, and Windows' pictures for them.
const BIN_STATES: [(&str, &str); 2] = [("empty", r"%SystemRoot%\System32\imageres.dll,-55"), ("full", r"%SystemRoot%\System32\imageres.dll,-54")];

/// How Windows had the values of one icon; a value that wasn't there is noted as missing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Values(BTreeMap<String, Option<Text>>);

/// Where the values are; another place in tests.
pub struct Place {
    hive: HKEY,
    root: String,
}

impl Place {
    pub fn windows() -> Self {
        Self { hive: HKEY_CURRENT_USER, root: r"Software\Microsoft\Windows\CurrentVersion\Explorer".into() }
    }

    fn key(&self, icon: &SystemIcon) -> String {
        format!(r"{}\CLSID\{}\DefaultIcon", self.root, icon.class)
    }

    /// Whether it lies on the desktop, as Windows' own setting says. Only the Recycle Bin does
    /// when nothing was ever set.
    pub fn shown(&self, icon: &SystemIcon) -> bool {
        match reg_number(self.hive, &format!(r"{}\HideDesktopIcons\NewStartPanel", self.root), icon.class) {
            Some(hidden) => hidden == 0,
            None => icon.class == BIN,
        }
    }

    pub fn values(&self, icon: &SystemIcon) -> Result<Values, String> {
        let names: &[&str] = if icon.class == BIN { &["", "empty", "full"] } else { &[""] };
        names.iter().map(|name| Ok((name.to_string(), reg::get(self.hive, &self.key(icon), name)?))).collect::<Result<_, _>>().map(Values)
    }

    /// The pictures an icon needs, by the value they belong to: "" for most, the two states for
    /// the bin. `original` is how Windows had it.
    pub fn pictures(icon: &SystemIcon, original: &Values) -> Vec<(&'static str, Picture)> {
        let of = |name: &str, default: &str| {
            let set = original.0.get(name).cloned().flatten().map(|value| value.text).filter(|text| !text.is_empty());
            set.and_then(|place| source::of_place(&place)).or_else(|| source::of_place(default))
        };
        if icon.class == BIN {
            BIN_STATES.iter().filter_map(|(name, default)| Some((*name, of(name, default)?))).collect()
        } else {
            of("", icon.default).map(|picture| ("", picture)).into_iter().collect()
        }
    }

    /// Which state the bin's current picture stands for.
    fn bin_state(now: &Values) -> &'static str {
        let value = |name: &str| now.0.get(name).cloned().flatten().map(|value| value.text.to_lowercase());
        if value("").is_some() && value("") == value("full") { "full" } else { "empty" }
    }

    /// Puts the tiles on. `tiles` as `pictures` named them: the value and the icon file.
    pub fn dress(&self, icon: &SystemIcon, tiles: &BTreeMap<&str, String>) -> Result<(), String> {
        let state = Self::bin_state(&self.values(icon)?);
        for (name, tile) in tiles {
            reg::set(self.hive, &self.key(icon), name, &Text::plain(format!("{tile},0")))?;
        }
        if icon.class == BIN {
            if let Some(tile) = tiles.get(state) {
                reg::set(self.hive, &self.key(icon), "", &Text::plain(format!("{tile},0")))?;
            }
        }
        Ok(())
    }

    /// Takes the tiles off. `mine` says whether a place is one of NOVA's tiles: a picture the
    /// user (or a theme) chose since stays. The bin may have changed its state in between.
    pub fn undress(&self, icon: &SystemIcon, original: &Values, mine: impl Fn(&str) -> bool) -> Result<(), String> {
        let now = self.values(icon)?;
        let state = Self::bin_state(&now);
        let key = self.key(icon);
        for (name, was) in &original.0 {
            let current = now.0.get(name).cloned().flatten();
            if !current.is_some_and(|value| mine(source::split_place(&value.text).0)) {
                continue;
            }
            let was = if icon.class == BIN && name.is_empty() && was.is_some() { original.0.get(state).cloned().flatten().or_else(|| was.clone()) } else { was.clone() };
            match was {
                Some(value) => reg::set(self.hive, &key, name, &value)?,
                None => reg::remove(self.hive, &key, name)?,
            }
        }
        if original.0.values().all(Option::is_none) {
            reg::remove_empty_key(self.hive, &key);
            reg::remove_empty_key(self.hive, key.trim_end_matches(r"\DefaultIcon"));
        }
        Ok(())
    }

    /// Whether any of its pictures is one of NOVA's tiles.
    pub fn wears(&self, icon: &SystemIcon, mine: impl Fn(&str) -> bool) -> bool {
        self.values(icon).is_ok_and(|values| values.0.values().flatten().any(|value| mine(source::split_place(&value.text).0)))
    }
}

fn reg_number(hive: HKEY, path: &str, name: &str) -> Option<u32> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_DWORD};
    let (mut value, mut len) = (0u32, 4u32);
    // SAFETY: the value is four bytes, as `len` says.
    let result = unsafe { RegGetValueW(hive, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut len)) };
    (result == ERROR_SUCCESS).then_some(value)
}

#[cfg(test)]
pub mod tests {
    use super::super::reg::tests::TestKey;
    use super::*;

    pub fn place(key: &TestKey) -> Place {
        Place { hive: HKEY_CURRENT_USER, root: key.0.clone() }
    }

    fn text(place: &Place, icon: &SystemIcon, name: &str) -> Option<String> {
        reg::get(place.hive, &place.key(icon), name).unwrap().map(|value| value.text)
    }

    #[test]
    fn the_bin_goes_there_and_back_whatever_state_it_is_in() {
        let key = TestKey::new("bin");
        let place = place(&key);
        let bin = &ALL[0];
        let windows = [("", ",-54"), ("empty", ",-55"), ("full", ",-54")];
        for (name, index) in windows {
            reg::set(place.hive, &place.key(bin), name, &Text::plain(format!(r"C:\WINDOWS\System32\imageres.dll{index}"))).unwrap();
        }
        let original = place.values(bin).unwrap();
        let tiles = BTreeMap::from([("empty", r"C:\NOVA\leer.ico".to_string()), ("full", r"C:\NOVA\voll.ico".to_string())]);
        let mine = |path: &str| path.starts_with(r"C:\NOVA\");
        assert!(!place.wears(bin, mine));
        place.dress(bin, &tiles).unwrap();
        assert_eq!(text(&place, bin, "").as_deref(), Some(r"C:\NOVA\voll.ico,0"));
        assert!(place.wears(bin, mine));
        // The user empties the bin: Windows copies the other picture over.
        reg::set(place.hive, &place.key(bin), "", &Text::plain(r"C:\NOVA\leer.ico,0")).unwrap();
        // Another look meanwhile keeps the state.
        place.dress(bin, &tiles).unwrap();
        assert_eq!(text(&place, bin, "").as_deref(), Some(r"C:\NOVA\leer.ico,0"));
        place.undress(bin, &original, mine).unwrap();
        assert_eq!(text(&place, bin, "").as_deref(), Some(r"C:\WINDOWS\System32\imageres.dll,-55"));
        assert_eq!(text(&place, bin, "full").as_deref(), Some(r"C:\WINDOWS\System32\imageres.dll,-54"));
        assert!(!place.wears(bin, mine));
    }

    #[test]
    fn a_key_that_was_not_there_is_gone_again_and_the_users_choice_stays() {
        let key = TestKey::new("pc");
        let place = place(&key);
        let pc = &ALL[1];
        let original = place.values(pc).unwrap();
        let tiles = BTreeMap::from([("", r"C:\NOVA\pc.ico".to_string())]);
        let mine = |path: &str| path.starts_with(r"C:\NOVA\");
        place.dress(pc, &tiles).unwrap();
        place.undress(pc, &original, mine).unwrap();
        assert!(!reg::key_exists(place.hive, &format!(r"{}\CLSID\{}", key.0, pc.class)));
        // A theme set its own picture since: it stays.
        place.dress(pc, &tiles).unwrap();
        reg::set(place.hive, &place.key(pc), "", &Text::plain(r"C:\Design\pc.ico")).unwrap();
        place.undress(pc, &original, mine).unwrap();
        assert_eq!(text(&place, pc, "").as_deref(), Some(r"C:\Design\pc.ico"));
        // Nothing set yet: only the bin lies on the desktop.
        assert!(place.shown(&ALL[0]) && !place.shown(pc));
    }

    #[test]
    fn windows_has_a_picture_for_each() {
        crate::shell::with_com(true, || {
            for icon in &ALL {
                let none = Values(BTreeMap::new());
                let pictures = Place::pictures(icon, &none);
                assert_eq!(pictures.len(), if icon.class == BIN { 2 } else { 1 }, "{}", icon.name);
            }
            Ok(())
        })
        .unwrap();
    }
}
