//! The little arrow on shortcuts.
//!
//! What works on Windows 11, build 26200 (tried 2026-12-16 in a process of its own, with the
//! registry redirected for that process only):
//! - Windows reads the arrow's picture from one place, for all accounts together:
//!   `HKEY_LOCAL_MACHINE\…\Explorer\Shell Icons`, value 29. The same value for a single account
//!   is ignored, so it takes administrator rights, once.
//! - A picture that is empty through and through gives black squares over every shortcut;
//!   Windows' own "blank" icons (shell32.dll,-50, imageres.dll,197) show something in the larger
//!   views. NOVA's empty icon (`picture::empty_icon_file`) is invisible in every size.
//! - A picture that isn't there any more covers every shortcut with a white sheet. So it lies
//!   in the folder for all accounts, and NOVA never deletes it, not even with the arrow back.
//! - There is no way to leave the arrow off single icons, such as NOVA's tiles: Explorer draws
//!   it over every shortcut. Only a small program inside Explorer could, and NOVA doesn't go there.
//! - Explorer reads the place when it starts. The change shows after it started anew, or after
//!   the next sign-in.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE};

use super::keep::put;
use super::picture::empty_icon_file;
use super::reg::{self, Text};
use super::source::{expanded, split_place};

const NAME: &str = "29";

/// How the place looked before NOVA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Was {
    pub value: Option<Text>,
    /// Whether the key "Shell Icons" was there at all.
    key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// As Windows comes.
    Shown,
    /// NOVA's empty picture is in its place.
    Hidden,
    /// Another program put its own picture there.
    Other,
}

pub struct Place {
    hive: HKEY,
    key: String,
    /// NOVA's folder for all accounts (see `admin`).
    folder: PathBuf,
}

impl Place {
    pub fn windows(folder: PathBuf) -> Self {
        Self { hive: HKEY_LOCAL_MACHINE, key: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons".into(), folder }
    }

    fn empty(&self) -> PathBuf {
        self.folder.join("ohne-pfeil.ico")
    }

    fn noted(&self) -> PathBuf {
        self.folder.join("pfeil.json")
    }

    fn is_mine(&self, value: &Text) -> bool {
        let path = expanded(split_place(&value.text).0);
        path.eq_ignore_ascii_case(&self.empty().to_string_lossy())
    }

    pub fn now(&self) -> Result<Was, String> {
        Ok(Was { value: reg::get(self.hive, &self.key, NAME)?, key: reg::key_exists(self.hive, &self.key) })
    }

    pub fn state(&self) -> Result<State, String> {
        Ok(match self.now()?.value {
            None => State::Shown,
            Some(value) if self.is_mine(&value) => State::Hidden,
            Some(_) => State::Other,
        })
    }

    /// Takes the arrow away. Needs administrator rights.
    pub fn hide(&self) -> Result<(), String> {
        let was = self.now()?;
        if was.value.as_ref().is_some_and(|value| self.is_mine(value)) && self.empty().is_file() {
            return Ok(());
        }
        if !was.value.as_ref().is_some_and(|value| self.is_mine(value)) {
            put(&self.noted(), &serde_json::to_vec(&was).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
        // The picture first: the value must never name one that isn't there.
        put(&self.empty(), &empty_icon_file()).map_err(|e| e.to_string())?;
        reg::set(self.hive, &self.key, NAME, &Text::plain(format!("{},0", self.empty().display())))
    }

    /// Gives the arrow back, or whatever was in its place before. Needs administrator rights.
    pub fn show(&self) -> Result<(), String> {
        if !self.now()?.value.is_some_and(|value| self.is_mine(&value)) {
            // Somebody changed it since; theirs stays.
            let _ = std::fs::remove_file(self.noted());
            return Ok(());
        }
        let was: Was = std::fs::read(self.noted()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Was { value: None, key: false });
        match &was.value {
            Some(value) => reg::set(self.hive, &self.key, NAME, value)?,
            None => reg::remove(self.hive, &self.key, NAME)?,
        }
        if !was.key {
            reg::remove_empty_key(self.hive, &self.key);
        }
        let _ = std::fs::remove_file(self.noted());
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::keep::tests::Temp;
    use super::super::reg::tests::TestKey;
    use super::*;
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;

    pub fn place(key: &TestKey, folder: PathBuf) -> Place {
        Place { hive: HKEY_CURRENT_USER, key: format!(r"{}\Shell Icons", key.0), folder }
    }

    #[test]
    fn takes_the_arrow_away_and_gives_it_back() {
        let (key, temp) = (TestKey::new("arrow"), Temp::new("arrow"));
        let place = place(&key, temp.0.join("alle"));
        assert_eq!(place.state(), Ok(State::Shown));
        place.hide().unwrap();
        place.hide().unwrap();
        assert_eq!(place.state(), Ok(State::Hidden));
        assert!(place.empty().is_file());
        place.show().unwrap();
        assert_eq!(place.state(), Ok(State::Shown));
        assert!(!reg::key_exists(place.hive, &place.key), "the key is gone too");
        assert!(place.empty().is_file(), "the picture stays: Explorer may still look for it");
        place.show().unwrap();
    }

    #[test]
    fn what_another_program_set_comes_back_or_stays() {
        let (key, temp) = (TestKey::new("arrow2"), Temp::new("arrow2"));
        let place = place(&key, temp.0.join("alle"));
        let theirs = Text { text: r"%windir%\Blank.ico,0".into(), variables: true };
        reg::set(place.hive, &place.key, NAME, &theirs).unwrap();
        assert_eq!(place.state(), Ok(State::Other));
        place.hide().unwrap();
        place.show().unwrap();
        assert_eq!(place.now().unwrap().value, Some(theirs.clone()));
        // Changed while NOVA's was on: not NOVA's to undo.
        place.hide().unwrap();
        let newer = Text::plain(r"C:\anders.ico");
        reg::set(place.hive, &place.key, NAME, &newer).unwrap();
        place.show().unwrap();
        assert_eq!(place.now().unwrap().value, Some(newer));
    }
}
