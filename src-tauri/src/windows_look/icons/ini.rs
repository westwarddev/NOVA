//! Small changes in Windows' oldest kind of settings file (`[Section]`, `Key=Value`): internet
//! shortcuts (.url) and a folder's desktop.ini. Every line NOVA isn't asked to change stays as
//! it is, with its spelling, its order and its line end; so does the way the file is written
//! (the PC's old one-byte alphabet, or two bytes per letter).

/// The text of a file, letter by letter: two-byte files as their letters, all others as their
/// bytes. That way nothing is translated back and forth and nothing can get lost.
struct Text {
    letters: Vec<u16>,
    wide: bool,
}

const MARK: [u8; 2] = [0xFF, 0xFE];

impl Text {
    fn read(bytes: &[u8]) -> Self {
        match bytes.strip_prefix(&MARK) {
            Some(rest) => Self { letters: rest.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect(), wide: true },
            None => Self { letters: bytes.iter().map(|byte| u16::from(*byte)).collect(), wide: false },
        }
    }

    fn bytes(&self) -> Vec<u8> {
        if self.wide {
            MARK.into_iter().chain(self.letters.iter().flat_map(|unit| unit.to_le_bytes())).collect()
        } else {
            self.letters.iter().map(|unit| *unit as u8).collect()
        }
    }

    fn encode(&self, value: &str) -> Option<Vec<u16>> {
        if self.wide {
            Some(value.encode_utf16().collect())
        } else {
            to_ansi(value).map(|bytes| bytes.into_iter().map(u16::from).collect())
        }
    }

    fn decode(&self, letters: &[u16]) -> String {
        if self.wide {
            String::from_utf16_lossy(letters)
        } else {
            from_ansi(&letters.iter().map(|unit| *unit as u8).collect::<Vec<_>>())
        }
    }

    /// Start and end of every line, its line end included.
    fn lines(&self) -> Vec<(usize, usize)> {
        let mut lines = Vec::new();
        let mut start = 0;
        while start < self.letters.len() {
            let end = self.letters[start..].iter().position(|c| *c == u16::from(b'\n')).map_or(self.letters.len(), |at| start + at + 1);
            lines.push((start, end));
            start = end;
        }
        lines
    }

    /// A line without its line end and the space around it: where it is, and its letters.
    fn trimmed(&self, (start, end): (usize, usize)) -> (usize, usize) {
        let blank = |c: &u16| matches!(*c, 0x20 | 0x09 | 0x0D | 0x0A);
        let line = &self.letters[start..end];
        let front = line.iter().take_while(|c| blank(c)).count();
        let back = line[front..].iter().rev().take_while(|c| blank(c)).count();
        (start + front, end - back)
    }

    /// The lines of a section, its title line first; none when there is no such section.
    fn section(&self, name: &str) -> Vec<(usize, usize)> {
        let title = |line: &(usize, usize)| {
            let (start, end) = self.trimmed(*line);
            let text = self.decode(&self.letters[start..end]);
            text.strip_prefix('[').and_then(|rest| rest.split(']').next()).map(str::to_lowercase)
        };
        let wanted = name.to_lowercase();
        let lines = self.lines();
        let Some(first) = lines.iter().position(|line| title(line).as_deref() == Some(&wanted)) else { return Vec::new() };
        let len = lines[first + 1..].iter().position(|line| title(line).is_some()).unwrap_or(lines.len() - first - 1);
        lines[first..=first + len].to_vec()
    }

    /// Where the value of `key` stands, without the space around it.
    fn value(&self, section: &[(usize, usize)], key: &str) -> Option<((usize, usize), (usize, usize))> {
        section.iter().skip(1).find_map(|line| {
            let (start, end) = self.trimmed(*line);
            let equals = start + self.letters[start..end].iter().position(|c| *c == u16::from(b'='))?;
            let (name_start, name_end) = self.trimmed((start, equals));
            if !self.decode(&self.letters[name_start..name_end]).eq_ignore_ascii_case(key) {
                return None;
            }
            let (value, _) = self.trimmed((equals + 1, end));
            Some((*line, (value.min(end), end)))
        })
    }
}

pub fn get(bytes: &[u8], section: &str, key: &str) -> Option<String> {
    let text = Text::read(bytes);
    let (_, (start, end)) = text.value(&text.section(section), key)?;
    Some(text.decode(&text.letters[start..end]))
}

/// The same file with `key` set, or without its line for `None`. Returns None when the value has
/// letters this file can't hold.
pub fn set(bytes: &[u8], section: &str, key: &str, value: Option<&str>) -> Option<Vec<u8>> {
    let mut text = Text::read(bytes);
    let lines = text.section(section);
    let found = text.value(&lines, key);
    match (found, value) {
        (Some((_, (start, end))), Some(value)) => {
            let value = text.encode(value)?;
            text.letters.splice(start..end, value);
        }
        (Some(((start, end), _)), None) => {
            text.letters.drain(start..end);
        }
        (None, None) => {}
        (None, Some(value)) => {
            let newline: &str = if text.letters.contains(&u16::from(b'\n')) && !text.letters.contains(&u16::from(b'\r')) { "\n" } else { "\r\n" };
            let line = text.encode(&format!("{key}={value}{newline}"))?;
            // Below the section's last written line; empty lines before the next section stay there.
            let last = lines.iter().rev().find(|line| {
                let (start, end) = text.trimmed(**line);
                start < end
            });
            let at = last.map_or(text.letters.len(), |line| line.1);
            let mut insert = Vec::new();
            if at > 0 && text.letters[at - 1] != u16::from(b'\n') {
                insert.extend(text.encode(newline)?);
            }
            if last.is_none() {
                insert.extend(text.encode(&format!("[{section}]{newline}"))?);
            }
            insert.extend(line);
            text.letters.splice(at..at, insert);
        }
    }
    Some(text.bytes())
}

/// Whether nothing is set in it any more, only titles and empty lines.
pub fn is_empty(bytes: &[u8]) -> bool {
    let text = Text::read(bytes);
    text.lines().into_iter().all(|line| {
        let (start, end) = text.trimmed(line);
        start >= end || text.letters[start] == u16::from(b'[')
    })
}

/// The PC's old one-byte alphabet; None when a letter isn't in it.
#[cfg(windows)]
pub fn to_ansi(text: &str) -> Option<Vec<u8>> {
    use windows::Win32::Globalization::{WideCharToMultiByte, CP_ACP, WC_NO_BEST_FIT_CHARS};
    if text.is_ascii() {
        return Some(text.as_bytes().to_vec());
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut out = vec![0u8; wide.len() * 4];
    let mut lost = windows::core::BOOL(0);
    // SAFETY: both buffers are passed with their lengths.
    let len = unsafe { WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, &wide, Some(&mut out), windows::core::PCSTR::null(), Some(&mut lost)) };
    out.truncate(usize::try_from(len).ok()?);
    (len > 0 && !lost.as_bool()).then_some(out)
}

#[cfg(windows)]
pub fn from_ansi(bytes: &[u8]) -> String {
    use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    if bytes.is_ascii() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut wide = vec![0u16; bytes.len() + 1];
    // SAFETY: both buffers are passed with their lengths; a letter never needs more units than bytes.
    let len = unsafe { MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide)) };
    String::from_utf16_lossy(&wide[..usize::try_from(len).unwrap_or(0)])
}

#[cfg(not(windows))]
pub fn to_ansi(text: &str) -> Option<Vec<u8>> {
    text.is_ascii().then(|| text.as_bytes().to_vec())
}

#[cfg(not(windows))]
pub fn from_ansi(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEAM: &str = "[{000214A0-0000-0000-C000-000000000046}]\r\nProp3=19,0\r\n[InternetShortcut]\r\nIDList=\r\nIconIndex=0\r\nURL=steam://rungameid/730\r\nIconFile=C:\\Steam\\games\\a.ico\r\n";

    #[test]
    fn changes_one_value_and_leaves_the_rest_alone() {
        let before = STEAM.as_bytes();
        assert_eq!(get(before, "InternetShortcut", "iconfile").as_deref(), Some(r"C:\Steam\games\a.ico"));
        let after = set(before, "InternetShortcut", "IconFile", Some(r"C:\NOVA\kachel.ico")).unwrap();
        assert_eq!(String::from_utf8(after.clone()).unwrap(), STEAM.replace(r"C:\Steam\games\a.ico", r"C:\NOVA\kachel.ico"));
        assert_eq!(set(&after, "InternetShortcut", "IconFile", Some(r"C:\Steam\games\a.ico")).unwrap(), before);
    }

    #[test]
    fn adds_and_removes_lines_in_the_right_section() {
        // A key of the same name in another section doesn't count, nor does one in a value.
        let before = b"[Other]\r\nIconFile=x\r\n\r\n[InternetShortcut]\r\nURL=https://example.com/?IconFile=1\r\n\r\n[Last]\r\na=1\r\n";
        assert_eq!(get(before, "InternetShortcut", "IconFile"), None);
        let after = set(before, "InternetShortcut", "IconFile", Some("tile.ico")).unwrap();
        assert_eq!(after, b"[Other]\r\nIconFile=x\r\n\r\n[InternetShortcut]\r\nURL=https://example.com/?IconFile=1\r\nIconFile=tile.ico\r\n\r\n[Last]\r\na=1\r\n");
        assert_eq!(set(&after, "internetshortcut", "ICONFILE", None).unwrap(), before);
        // No line end at the end, an empty value, no section yet, an empty file.
        assert_eq!(set(b"[A]\nb=1", "A", "c", Some("2")).unwrap(), b"[A]\nb=1\nc=2\n");
        assert_eq!(set(b"[A]\r\nb= \r\n", "A", "b", Some("2")).unwrap(), b"[A]\r\nb=2 \r\n");
        assert_eq!(set(b"[A]\r\nb=1\r\n", "C", "d", Some("2")).unwrap(), b"[A]\r\nb=1\r\n[C]\r\nd=2\r\n");
        assert_eq!(set(b"", "C", "d", Some("2")).unwrap(), b"[C]\r\nd=2\r\n");
        assert_eq!(set(b"[A]\r\n", "C", "d", None).unwrap(), b"[A]\r\n");
    }

    #[test]
    fn keeps_the_way_a_file_is_written() {
        let wide: Vec<u8> = MARK.into_iter().chain("[.ShellClassInfo]\r\nInfoTip=Фото\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let after = set(&wide, ".ShellClassInfo", "IconResource", Some("C:\\Ж\\a.ico,0")).unwrap();
        assert!(after.starts_with(&MARK));
        assert_eq!(get(&after, ".ShellClassInfo", "IconResource").as_deref(), Some("C:\\Ж\\a.ico,0"));
        assert_eq!(get(&after, ".ShellClassInfo", "infotip").as_deref(), Some("Фото"));
        assert_eq!(set(&after, ".ShellClassInfo", "IconResource", None).unwrap(), wide);
        // Bytes that mean nothing to this PC's alphabet stay what they are.
        let odd = b"[A]\r\nname=\x81\xfe\xff\r\n";
        let after = set(odd, "A", "x", Some("1")).unwrap();
        assert_eq!(set(&after, "A", "x", None).unwrap(), odd);
        #[cfg(windows)]
        assert_eq!(set(odd, "A", "x", Some("漢字")).is_some(), to_ansi("漢字").is_some());
    }
}
