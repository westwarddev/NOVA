//! What starts with Windows, and Windows' own on/off switch for it (NOVA 2.0, page "Aufräumen").
//!
//! Windows keeps the entries in its Run keys and, beside them, a small record per entry that
//! says whether it may run: the one Task Manager and Settings → Apps → Autostart write. NOVA
//! flips the same record, so an entry is never removed, and what NOVA switches off can be
//! switched on again here or in Windows. Only this account's entries can be switched; those
//! for every account need administrator rights and stay Windows' business, and NOVA's own
//! entry is switched in NOVA's settings.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StartupApp {
    pub name: String,
    /// "user": this account's entry, NOVA can switch it. "machine": for every account, shown only.
    pub scope: &'static str,
    pub enabled: bool,
    /// NOVA's own entry.
    pub own: bool,
}

/// The name NOVA's own entry carries (see `desktop::autostart`).
const OWN_NAME: &str = "NOVA";

/// Where Windows keeps this account's entries and their switches.
#[cfg(windows)]
const WINDOWS: &str = "Software\\Microsoft\\Windows\\CurrentVersion";

/// Windows' record of a switch: twelve bytes. The first is even for on and odd for off; when
/// off, the last eight hold the moment it was switched off. No record means on.
fn record_is_on(record: &[u8]) -> bool {
    record.first().is_none_or(|first| first & 1 == 0)
}

fn record(on: bool, filetime: u64) -> [u8; 12] {
    let mut bytes = [0u8; 12];
    bytes[0] = if on { 2 } else { 3 };
    if !on {
        bytes[4..].copy_from_slice(&filetime.to_le_bytes());
    }
    bytes
}

/// Now, the way Windows counts: 100-nanosecond steps since 1601.
fn filetime_now() -> u64 {
    let since_1970 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since_1970.as_secs() + 11_644_473_600) * 10_000_000 + u64::from(since_1970.subsec_nanos() / 100)
}

fn sorted(mut apps: Vec<StartupApp>) -> Vec<StartupApp> {
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(b.scope.cmp(a.scope)));
    apps
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, RRF_RT_REG_BINARY};

    /// The names of the values in a key; none when the key isn't there.
    fn names(hive: HKEY, path: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut key = HKEY::default();
        // SAFETY: valid strings and out pointers; the opened key is closed.
        unsafe {
            if RegOpenKeyExW(hive, &HSTRING::from(path), None, KEY_READ, &mut key) != ERROR_SUCCESS {
                return found;
            }
            for index in 0.. {
                let mut name = [0u16; 512];
                let mut len = name.len() as u32;
                if RegEnumValueW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS {
                    break;
                }
                found.push(String::from_utf16_lossy(&name[..len as usize]));
            }
            let _ = RegCloseKey(key);
        }
        found
    }

    fn is_on(hive: HKEY, switches: &str, name: &str) -> bool {
        let mut data = [0u8; 32];
        let mut size = data.len() as u32;
        // SAFETY: the buffer and its size in bytes are passed together.
        let result = unsafe { RegGetValueW(hive, &HSTRING::from(switches), &HSTRING::from(name), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)) };
        // No record, or one NOVA can't read: Windows never switched it off.
        result != ERROR_SUCCESS || record_is_on(&data[..(size as usize).min(data.len())])
    }

    /// This account's entries below `root` (Windows' own place, or a throwaway one in tests).
    pub fn user_apps(root: &str) -> Vec<StartupApp> {
        let switches = format!("{root}\\Explorer\\StartupApproved\\Run");
        names(HKEY_CURRENT_USER, &format!("{root}\\Run"))
            .into_iter()
            .map(|name| StartupApp { enabled: is_on(HKEY_CURRENT_USER, &switches, &name), own: name.eq_ignore_ascii_case(OWN_NAME), scope: "user", name })
            .collect()
    }

    /// The entries for every account, 64 and 32 bit: read only.
    fn machine_apps() -> Vec<StartupApp> {
        let places = [
            ("Software\\Microsoft\\Windows\\CurrentVersion\\Run", "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run"),
            ("Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run", "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32"),
        ];
        places
            .into_iter()
            .flat_map(|(run, switches)| names(HKEY_LOCAL_MACHINE, run).into_iter().map(move |name| StartupApp { enabled: is_on(HKEY_LOCAL_MACHINE, switches, &name), own: false, scope: "machine", name }))
            .collect()
    }

    pub fn list() -> Vec<StartupApp> {
        let mut apps = user_apps(WINDOWS);
        apps.extend(machine_apps());
        sorted(apps)
    }

    /// Flips Windows' switch for one of this account's entries below `root`. The entry itself
    /// is never touched, and anything that isn't such an entry is refused.
    pub fn switch(root: &str, name: &str, on: bool) -> Result<(), String> {
        if name.eq_ignore_ascii_case(OWN_NAME) {
            return Err("Ob NOVA selbst mit Windows startet, stellst du in NOVAs Einstellungen ein.".into());
        }
        if !names(HKEY_CURRENT_USER, &format!("{root}\\Run")).iter().any(|known| known == name) {
            return Err(format!("„{name}“ steht nicht in deinem Autostart."));
        }
        let bytes = record(on, filetime_now());
        // SAFETY: the data pointer and its exact length are passed together; the strings outlive the call.
        let result = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{root}\\Explorer\\StartupApproved\\Run")), &HSTRING::from(name), REG_BINARY.0, Some(bytes.as_ptr().cast()), bytes.len() as u32) };
        if result.is_ok() {
            Ok(())
        } else {
            Err(format!("Windows hat die Änderung abgelehnt ({}).", result.0))
        }
    }

    pub fn set_enabled(name: &str, on: bool) -> Result<(), String> {
        switch(WINDOWS, name, on)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub fn list() -> Vec<StartupApp> {
        Vec::new()
    }

    pub fn set_enabled(_: &str, _: bool) -> Result<(), String> {
        Err("Das geht nur unter Windows.".into())
    }
}

/// Everything that starts with Windows, by name.
pub fn list() -> Vec<StartupApp> {
    platform::list()
}

/// Switches one of this account's entries on or off, the way Windows' own settings do.
pub fn set_enabled(name: &str, on: bool) -> Result<(), String> {
    platform::set_enabled(name, on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_windows_record_of_a_switch() {
        assert!(record_is_on(&[]), "no record means on");
        assert!(record_is_on(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(record_is_on(&[6, 0, 0, 0]));
        assert!(!record_is_on(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(!record_is_on(&[7]));

        assert_eq!(record(true, 99), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let off = record(false, 0x0102_0304_0506_0708);
        assert_eq!(off, [3, 0, 0, 0, 8, 7, 6, 5, 4, 3, 2, 1]);
        assert!(!record_is_on(&off));
        // Some moment after 2020, counted from 1601.
        assert!(filetime_now() > 132_000_000_000_000_000);
    }

    #[test]
    fn lists_by_name_with_this_accounts_entry_first() {
        let app = |name: &str, scope: &'static str| StartupApp { name: name.into(), scope, enabled: true, own: false };
        let names: Vec<(String, &str)> = sorted(vec![app("steam", "machine"), app("Discord", "user"), app("Steam", "user")]).into_iter().map(|a| (a.name, a.scope)).collect();
        assert_eq!(names, [("Discord".to_string(), "user"), ("Steam".to_string(), "user"), ("steam".to_string(), "machine")]);
    }

    /// A place of its own in the registry that goes away with the test: the real Run key is never written.
    #[cfg(windows)]
    struct Scratch(String);

    #[cfg(windows)]
    impl Scratch {
        fn new(label: &str) -> Self {
            // A key of its own right under Software, so tests running side by side never share one.
            Scratch(format!("Software\\NOVA-Test-startup-{}-{label}", std::process::id()))
        }

        fn add(&self, name: &str) {
            use windows::core::HSTRING;
            use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
            let command = HSTRING::from("C:\\Example\\example.exe");
            // SAFETY: a NUL-terminated UTF-16 string whose byte length is passed exactly.
            let result = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("{}\\Run", self.0)), &HSTRING::from(name), REG_SZ.0, Some(command.as_ptr().cast()), ((command.len() + 1) * 2) as u32) };
            assert!(result.is_ok());
        }
    }

    #[cfg(windows)]
    impl Drop for Scratch {
        fn drop(&mut self) {
            use windows::core::HSTRING;
            use windows::Win32::System::Registry::{RegDeleteKeyW, RegDeleteTreeW, HKEY_CURRENT_USER};
            // SAFETY: valid strings; only this test's own key and what is below it.
            unsafe {
                let key = HSTRING::from(self.0.as_str());
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &key);
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &key);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn switches_an_entry_off_and_on_without_removing_it() {
        let scratch = Scratch::new("switch");
        scratch.add("Example");
        let state = || platform::user_apps(&scratch.0);
        assert_eq!(state(), [StartupApp { name: "Example".into(), scope: "user", enabled: true, own: false }]);

        platform::switch(&scratch.0, "Example", false).unwrap();
        assert_eq!(state(), [StartupApp { name: "Example".into(), scope: "user", enabled: false, own: false }]);

        platform::switch(&scratch.0, "Example", true).unwrap();
        assert_eq!(state(), [StartupApp { name: "Example".into(), scope: "user", enabled: true, own: false }]);
    }

    #[cfg(windows)]
    #[test]
    fn refuses_what_is_not_this_accounts_entry_and_novas_own() {
        let scratch = Scratch::new("refuse");
        scratch.add("Example");
        scratch.add("NOVA");
        assert!(platform::switch(&scratch.0, "Unknown", false).is_err());
        assert!(platform::switch(&scratch.0, "NOVA", false).is_err());
        let apps = platform::user_apps(&scratch.0);
        assert!(apps.iter().all(|app| app.enabled), "nothing was switched");
        assert!(apps.iter().any(|app| app.name == "NOVA" && app.own));
    }

    #[test]
    fn the_real_list_is_only_read() {
        // Looks at this PC's real entries twice; nothing may differ, because nothing was changed.
        assert_eq!(list(), list());
    }
}
