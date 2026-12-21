//! Text values in the registry: read, write, take away, and see whether a key is still needed.

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{RegCreateKeyExW, RegCloseKey, RegDeleteKeyValueW, RegDeleteKeyW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, RegSetKeyValueW, HKEY, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE};

use serde::{Deserialize, Serialize};

/// A text as it stands in the registry; some carry variables like %SystemRoot%.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Text {
    pub text: String,
    pub variables: bool,
}

impl Text {
    pub fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), variables: false }
    }
}

/// None when there is no such value; another kind of value than text is an error, so that
/// nothing is replaced that couldn't be brought back.
pub fn get(hive: HKEY, path: &str, name: &str) -> Result<Option<Text>, String> {
    let mut key = HKEY::default();
    // SAFETY: valid strings and out pointers; the buffer is passed with its length in bytes; the
    // opened key is closed.
    unsafe {
        match RegOpenKeyExW(hive, &HSTRING::from(path), None, KEY_READ, &mut key) {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            error => return Err(said(error.0)),
        }
        let mut kind = REG_VALUE_TYPE::default();
        let mut buffer = vec![0u16; 4096];
        let mut len = (buffer.len() * 2) as u32;
        let result = RegQueryValueExW(key, &HSTRING::from(name), None, Some(&mut kind), Some(buffer.as_mut_ptr().cast()), Some(&mut len));
        let _ = RegCloseKey(key);
        match result {
            ERROR_SUCCESS if matches!(kind, REG_SZ | REG_EXPAND_SZ) => {
                let wide = &buffer[..len as usize / 2];
                let end = wide.iter().position(|unit| *unit == 0).unwrap_or(wide.len());
                Ok(Some(Text { text: String::from_utf16_lossy(&wide[..end]), variables: kind == REG_EXPAND_SZ }))
            }
            ERROR_SUCCESS => Err("In der Windows-Registrierung steht dort etwas Unerwartetes.".into()),
            ERROR_FILE_NOT_FOUND => Ok(None),
            error => Err(said(error.0)),
        }
    }
}

pub fn key_exists(hive: HKEY, path: &str) -> bool {
    let mut key = HKEY::default();
    // SAFETY: valid string and out pointer; the opened key is closed.
    unsafe {
        let found = RegOpenKeyExW(hive, &HSTRING::from(path), None, KEY_READ, &mut key) == ERROR_SUCCESS;
        if found {
            let _ = RegCloseKey(key);
        }
        found
    }
}

/// Sets a value, its key too if need be.
pub fn set(hive: HKEY, path: &str, name: &str, value: &Text) -> Result<(), String> {
    let wide: Vec<u16> = value.text.encode_utf16().chain([0]).collect();
    let kind = if value.variables { REG_EXPAND_SZ } else { REG_SZ };
    let mut key = HKEY::default();
    // SAFETY: valid strings; the data is passed with its length in bytes; the key is closed.
    let result = unsafe {
        let made = RegCreateKeyExW(hive, &HSTRING::from(path), None, PWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None);
        if made != ERROR_SUCCESS {
            made
        } else {
            let _ = RegCloseKey(key);
            RegSetKeyValueW(hive, &HSTRING::from(path), &HSTRING::from(name), kind.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32)
        }
    };
    if result == ERROR_SUCCESS { Ok(()) } else { Err(said(result.0)) }
}

pub fn remove(hive: HKEY, path: &str, name: &str) -> Result<(), String> {
    // SAFETY: valid strings.
    let result = unsafe { RegDeleteKeyValueW(hive, &HSTRING::from(path), &HSTRING::from(name)) };
    if matches!(result, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND) { Ok(()) } else { Err(said(result.0)) }
}

/// Takes a key away that nobody uses: without values and without keys below it.
pub fn remove_empty_key(hive: HKEY, path: &str) {
    let mut key = HKEY::default();
    let (mut keys, mut values) = (1u32, 1u32);
    // SAFETY: valid strings and out pointers; the opened key is closed.
    unsafe {
        if RegOpenKeyExW(hive, &HSTRING::from(path), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return;
        }
        let asked = RegQueryInfoKeyW(key, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None);
        let _ = RegCloseKey(key);
        if asked == ERROR_SUCCESS && keys == 0 && values == 0 {
            let _ = RegDeleteKeyW(hive, &HSTRING::from(path));
        }
    }
}

fn said(code: u32) -> String {
    // 5: access denied.
    if code == 5 { "Windows lässt NOVA das hier nicht ändern.".into() } else { format!("Windows hat die Änderung abgelehnt ({code}).") }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};

    /// A throwaway key of this test run; it goes away with the value.
    pub struct TestKey(pub String);

    impl TestKey {
        pub fn new(name: &str) -> Self {
            Self(format!("Software\\NOVA-Test-{}\\{name}", std::process::id()))
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            // SAFETY: a key only this test run made.
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0));
            }
            // The last test takes the parent along.
            remove_empty_key(HKEY_CURRENT_USER, self.0.rsplit_once('\\').unwrap().0);
        }
    }

    #[test]
    fn texts_come_and_go() {
        let key = TestKey::new("reg");
        let hive = HKEY_CURRENT_USER;
        assert_eq!(get(hive, &key.0, "29"), Ok(None));
        let value = Text { text: r"%SystemRoot%\Größe.ico,0".into(), variables: true };
        set(hive, &key.0, "29", &value).unwrap();
        set(hive, &key.0, "", &Text::plain("Standard")).unwrap();
        assert_eq!(get(hive, &key.0, "29"), Ok(Some(value)));
        assert_eq!(get(hive, &key.0, ""), Ok(Some(Text::plain("Standard"))));
        remove(hive, &key.0, "29").unwrap();
        remove(hive, &key.0, "29").unwrap();
        remove_empty_key(hive, &key.0);
        assert!(key_exists(hive, &key.0), "one value is left");
        remove(hive, &key.0, "").unwrap();
        remove_empty_key(hive, &key.0);
        assert!(!key_exists(hive, &key.0));
    }
}
