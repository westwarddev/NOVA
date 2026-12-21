//! Mac dots on every program's windows: Windows has no setting for that, only a program that
//! hooks into Windows' window manager can draw them. The one that does is Windhawk with the mod
//! "Caption Buttons Customizer", neither of them NOVA's. NOVA only looks whether they are there;
//! it installs nothing, switches nothing and changes none of their settings.

use serde::Serialize;

/// The mod's name in Windhawk's own list.
const DOTS: &str = "caption-buttons-customizer";
pub const DOTS_PAGE: &str = "https://windhawk.net/mods/caption-buttons-customizer";
pub const HOME_PAGE: &str = "https://windhawk.net/";

/// Mods that set the same things on windows as NOVA does, from inside each program: they win.
const RIVALS: &[(&str, &str)] = &[
    ("win11-accent-border", "Win11 Accent Border"),
    ("translucent-windows", "Translucent Windows"),
    ("window-border-customizer", "Window Border Customizer"),
    ("win11-custom-title-bar-colours", "Windows 11 Custom Title Bar Colours"),
    ("auto-custom-titlebar-colors", "Auto Custom Titlebar Colors"),
    ("standard-title-bar-colors", "Standard Title Bar Colors"),
    ("disable-rounded-corners", "Disable Rounded Corners"),
    ("custom-corner-radius", "Custom Corner Radius"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Windhawk {
    pub installed: bool,
    /// "1.7.3"
    pub version: Option<String>,
    /// The mod with the dots: none, "off" or "on".
    pub dots: Option<&'static str>,
    /// Mods switched on that change the same things as NOVA here.
    pub rivals: Vec<&'static str>,
}

/// What its own notes in the registry say: the version, and each mod with whether it is on.
fn sum_up(version: Option<String>, program: bool, mods: &[(String, bool)]) -> Windhawk {
    // A mod the user changed in Windhawk's editor carries "local@" in front.
    let is_on = |id: &str| mods.iter().filter(|(name, _)| name.strip_prefix("local@").unwrap_or(name) == id).map(|(_, on)| *on).reduce(|a, b| a || b);
    let installed = program || version.is_some();
    Windhawk {
        installed,
        version,
        dots: is_on(DOTS).filter(|_| installed).map(|on| if on { "on" } else { "off" }),
        rivals: RIVALS.iter().filter(|(id, _)| installed && is_on(id) == Some(true)).map(|(_, name)| *name).collect(),
    }
}

#[cfg(windows)]
pub fn look() -> Windhawk {
    let program = std::env::var_os("ProgramFiles").is_some_and(|dir| std::path::Path::new(&dir).join("Windhawk").join("windhawk.exe").is_file());
    let version = [r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Windhawk", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Windhawk"].iter().find_map(|key| registry::text(key, "DisplayVersion"));
    let version = version.filter(|v| v.len() <= 20 && v.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)));
    // Without the program, what its uninstaller left behind says nothing.
    if !program {
        return Windhawk::default();
    }
    const MODS: &str = r"SOFTWARE\Windhawk\Engine\Mods";
    let mods: Vec<(String, bool)> = registry::keys_in(MODS).into_iter().map(|name| (name.clone(), registry::number(&format!("{MODS}\\{name}"), "Disabled").unwrap_or(0) == 0)).collect();
    sum_up(version, program, &mods)
}

/// This Windows, "26200.9974": it decides whether a tool that hooks into Windows still fits.
#[cfg(windows)]
pub fn build() -> Option<String> {
    const VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = registry::text(VERSION, "CurrentBuild").filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()))?;
    Some(registry::number(VERSION, "UBR").map_or(build.clone(), |update| format!("{build}.{update}")))
}

#[cfg(not(windows))]
pub fn look() -> Windhawk {
    Windhawk::default()
}

#[cfg(not(windows))]
pub fn build() -> Option<String> {
    None
}

/// Reading only.
#[cfg(windows)]
mod registry {
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};

    pub fn number(key: &str, name: &str) -> Option<u32> {
        let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
        // SAFETY: a u32 and its size are passed together; only a DWORD is accepted.
        let result = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then_some(value)
    }

    pub fn text(key: &str, name: &str) -> Option<String> {
        let mut value = [0u16; 128];
        let mut size = size_of_val(&value) as u32;
        // SAFETY: the buffer and its size in bytes are passed together; Windows ends the text with a 0.
        let result = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(value.as_mut_ptr().cast()), Some(&mut size)) };
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(value.split(|c| *c == 0).next().unwrap_or_default()))
    }

    /// The names of the keys below one (at most 500).
    pub fn keys_in(path: &str) -> Vec<String> {
        let mut key = HKEY::default();
        let mut names = Vec::new();
        // SAFETY: an out pointer for the key, which is closed below; each name's buffer is passed with its length.
        unsafe {
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(HSTRING::from(path).as_ptr()), None, KEY_READ, &mut key) != ERROR_SUCCESS {
                return names;
            }
            for index in 0..500 {
                let mut name = [0u16; 256];
                let mut len = name.len() as u32;
                if RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                    break;
                }
                names.push(String::from_utf16_lossy(&name[..len as usize]));
            }
            let _ = RegCloseKey(key);
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_up_what_windhawk_notes_about_itself() {
        let mods = |list: &[(&str, bool)]| list.iter().map(|(name, on)| (name.to_string(), *on)).collect::<Vec<_>>();
        let none = sum_up(Some("1.7.3".into()), true, &mods(&[("translucent-windows", false), ("island-media-controls", true)]));
        assert_eq!(none, Windhawk { installed: true, version: Some("1.7.3".into()), dots: None, rivals: vec![] });
        assert_eq!(sum_up(None, true, &mods(&[("caption-buttons-customizer", false)])).dots, Some("off"));
        assert_eq!(sum_up(None, true, &mods(&[("caption-buttons-customizer", false), ("local@caption-buttons-customizer", true)])).dots, Some("on"));
        assert_eq!(sum_up(None, true, &mods(&[("translucent-windows", true)])).rivals, ["Translucent Windows"]);
        assert_eq!(sum_up(None, false, &mods(&[("caption-buttons-customizer", true)])), Windhawk::default());
    }

    #[test]
    fn only_looks() {
        // Twice the same on this PC, whatever is installed; nothing is written anywhere.
        assert_eq!(look(), look());
    }
}
