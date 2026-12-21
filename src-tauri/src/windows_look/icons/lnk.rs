//! A shortcut's icon, changed in the file itself and nowhere else.
//!
//! Windows' own way (IShellLink, then Save) writes the whole shortcut anew and may touch what
//! NOVA has no business with: tracking data, the relative path, an installer's marks. The
//! format is documented (MS-SHLLINK), so NOVA takes the file apart, exchanges the icon's place
//! and puts everything else back byte for byte. A file that doesn't come out identical when
//! nothing is changed is one NOVA doesn't understand, and it keeps its hands off.

const HEADER: usize = 76;
const CLASS: [u8; 16] = [0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const FLAGS_AT: usize = 20;
const INDEX_AT: usize = 56;

const HAS_ID_LIST: u32 = 0x1;
const HAS_LINK_INFO: u32 = 0x2;
/// Name, relative path, working folder, arguments, icon: in this order, one flag each.
const STRINGS: [u32; 5] = [0x4, 0x8, 0x10, 0x20, HAS_ICON];
const HAS_ICON: u32 = 0x40;
const IS_UNICODE: u32 = 0x80;
/// The icon's place is written once more, with variables like %windir%, and that one counts.
const HAS_EXPANDED_ICON: u32 = 0x4000;
const EXPANDED_ICON: u32 = 0xA000_0007;

const ICON: usize = 4;

#[derive(Debug, Clone, PartialEq)]
struct Block {
    signature: u32,
    /// The whole block, its size in front.
    bytes: Vec<u8>,
}

/// A shortcut in its parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    header: Vec<u8>,
    /// What it starts: NOVA only carries these along.
    target: Vec<u8>,
    /// Each with its length in front, as it stands in the file.
    strings: [Option<Vec<u8>>; 5],
    blocks: Vec<Block>,
    /// The end mark, and whatever follows it.
    end: Vec<u8>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?)))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

impl Link {
    /// None for anything that isn't a whole, understandable shortcut.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if u32_at(bytes, 0)? as usize != HEADER || bytes.get(4..20)? != CLASS {
            return None;
        }
        let header = bytes.get(..HEADER)?.to_vec();
        let flags = u32_at(bytes, FLAGS_AT)?;
        let mut at = HEADER;
        if flags & HAS_ID_LIST != 0 {
            at += 2 + u16_at(bytes, at)?;
        }
        if flags & HAS_LINK_INFO != 0 {
            at += (u32_at(bytes, at)? as usize).max(4);
        }
        let target = bytes.get(HEADER..at)?.to_vec();
        let wide = if flags & IS_UNICODE != 0 { 2 } else { 1 };
        let mut strings = [const { None }; 5];
        for (string, flag) in strings.iter_mut().zip(STRINGS) {
            if flags & flag != 0 {
                let len = 2 + u16_at(bytes, at)? * wide;
                *string = Some(bytes.get(at..at + len)?.to_vec());
                at += len;
            }
        }
        let mut blocks = Vec::new();
        while let Some(size) = u32_at(bytes, at).filter(|size| *size >= 8) {
            let block = bytes.get(at..at + size as usize)?.to_vec();
            blocks.push(Block { signature: u32_at(&block, 4)?, bytes: block });
            at += size as usize;
        }
        // Old programs leave the end mark out; a file cut off in the middle ends in odd bytes.
        let end = bytes.get(at..)?.to_vec();
        if !end.is_empty() && u32_at(&end, 0).is_none_or(|mark| mark >= 4) {
            return None;
        }
        let link = Self { header, target, strings, blocks, end };
        (link.bytes() == bytes).then_some(link)
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = self.header.clone();
        out.extend_from_slice(&self.target);
        self.strings.iter().flatten().for_each(|string| out.extend_from_slice(string));
        self.blocks.iter().for_each(|block| out.extend_from_slice(&block.bytes));
        out.extend_from_slice(&self.end);
        out
    }

    fn flags(&self) -> u32 {
        u32_at(&self.header, FLAGS_AT).unwrap_or(0)
    }

    fn set_flag(&mut self, flag: u32, on: bool) {
        let flags = if on { self.flags() | flag } else { self.flags() & !flag };
        self.header[FLAGS_AT..FLAGS_AT + 4].copy_from_slice(&flags.to_le_bytes());
    }

    /// Where its icon comes from, as plainly written; None when it is the target's own icon.
    pub fn icon(&self) -> Option<String> {
        let string = self.strings[ICON].as_ref()?.get(2..)?;
        Some(if self.flags() & IS_UNICODE != 0 {
            let wide: Vec<u16> = string.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
            String::from_utf16_lossy(&wide)
        } else {
            super::ini::from_ansi(string)
        })
    }

    /// The first icon of `path` becomes its icon. False when the path can't be written there.
    pub fn set_icon(&mut self, path: &str) -> bool {
        let string = if self.flags() & IS_UNICODE != 0 {
            let wide: Vec<u16> = path.encode_utf16().collect();
            counted(wide.len(), wide.iter().flat_map(|unit| unit.to_le_bytes()).collect())
        } else {
            super::ini::to_ansi(path).and_then(|text| counted(text.len(), text))
        };
        let Some(string) = string else { return false };
        self.strings[ICON] = Some(string);
        self.set_flag(HAS_ICON, true);
        self.set_flag(HAS_EXPANDED_ICON, false);
        self.blocks.retain(|block| block.signature != EXPANDED_ICON);
        self.header[INDEX_AT..INDEX_AT + 4].fill(0);
        true
    }

    /// No icon of its own: Windows shows the one of what it starts.
    pub fn clear_icon(&mut self) {
        self.strings[ICON] = None;
        self.set_flag(HAS_ICON, false);
        self.set_flag(HAS_EXPANDED_ICON, false);
        self.blocks.retain(|block| block.signature != EXPANDED_ICON);
        self.header[INDEX_AT..INDEX_AT + 4].fill(0);
    }

    /// Takes over the icon's place, and only that, from another version of the same shortcut.
    pub fn icon_like(&mut self, other: &Self) {
        // Text is written in two ways; a version in the other way can't be mixed in as it is.
        if self.flags() & IS_UNICODE == other.flags() & IS_UNICODE {
            self.strings[ICON] = other.strings[ICON].clone();
            self.set_flag(HAS_ICON, other.flags() & HAS_ICON != 0);
        } else {
            self.strings[ICON] = None;
            self.set_flag(HAS_ICON, false);
            if let Some(path) = other.icon() {
                self.set_icon(&path);
            }
        }
        self.header[INDEX_AT..INDEX_AT + 4].copy_from_slice(&other.header[INDEX_AT..INDEX_AT + 4]);
        self.blocks.retain(|block| block.signature != EXPANDED_ICON);
        let expanded: Vec<Block> = other.blocks.iter().filter(|block| block.signature == EXPANDED_ICON).cloned().collect();
        self.set_flag(HAS_EXPANDED_ICON, other.flags() & HAS_EXPANDED_ICON != 0);
        self.blocks.extend(expanded);
    }
}

fn counted(len: usize, text: Vec<u8>) -> Option<Vec<u8>> {
    // Windows itself reads no more than this many characters here.
    let count = u16::try_from(len).ok().filter(|len| *len < 260)?;
    Some(count.to_le_bytes().into_iter().chain(text).collect())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn text(value: &str) -> Vec<u8> {
        let wide: Vec<u16> = value.encode_utf16().collect();
        counted(wide.len(), wide.iter().flat_map(|unit| unit.to_le_bytes()).collect()).unwrap()
    }

    fn block(signature: u32, body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_le_bytes()[..], &signature.to_le_bytes(), body].concat()
    }

    /// A shortcut like an installer writes it: icon once plainly and once with variables.
    pub fn sample(arguments: &str) -> Vec<u8> {
        let mut header = vec![0u8; HEADER];
        header[0] = HEADER as u8;
        header[4..20].copy_from_slice(&CLASS);
        let flags = HAS_ID_LIST | HAS_LINK_INFO | 0x4 | 0x20 | HAS_ICON | IS_UNICODE | HAS_EXPANDED_ICON | 0x2000;
        header[FLAGS_AT..FLAGS_AT + 4].copy_from_slice(&flags.to_le_bytes());
        header[INDEX_AT] = 3;
        let id_list = [&[4u8, 0][..], &[2, 0, 0, 0]].concat();
        let info = [&12u32.to_le_bytes()[..], &[7; 8]].concat();
        [header, id_list, info, text("Ein Programm"), text(arguments), text(r"C:\Programme\App\app.ico"), block(0xA000_0003, &[9; 20]), block(EXPANDED_ICON, &[5; 40]), block(0xA000_0009, &[1; 6]), vec![0; 4]].concat()
    }

    #[test]
    fn exchanges_the_icon_and_nothing_else() {
        let original = sample("--start");
        let before = Link::read(&original).unwrap();
        assert_eq!(before.bytes(), original);
        assert_eq!(before.icon().as_deref(), Some(r"C:\Programme\App\app.ico"));

        let mut tiled = before.clone();
        assert!(tiled.set_icon(r"C:\Users\Jürgen\NOVA\kachel.ico"));
        let tiled = Link::read(&tiled.bytes()).unwrap();
        assert_eq!(tiled.icon().as_deref(), Some(r"C:\Users\Jürgen\NOVA\kachel.ico"));
        assert_eq!(tiled.header[INDEX_AT], 0);
        assert_eq!((&tiled.target, &tiled.strings[..4]), (&before.target, &before.strings[..4]));
        assert_eq!(tiled.blocks.iter().map(|b| b.signature).collect::<Vec<_>>(), [0xA000_0003, 0xA000_0009]);
        assert_eq!(tiled.flags() & 0x2000, 0x2000, "still starts as administrator");
    }

    #[test]
    fn the_old_icon_goes_into_a_shortcut_changed_meanwhile() {
        let original = Link::read(&sample("--start")).unwrap();
        // The installer changed the arguments after NOVA had put its tile on.
        let mut changed = Link::read(&sample("--neu")).unwrap();
        changed.set_icon(r"C:\NOVA\kachel.ico");
        changed.icon_like(&original);
        let changed = Link::read(&changed.bytes()).unwrap();
        assert_eq!(changed.icon(), original.icon());
        assert_eq!(changed.header, original.header);
        assert_eq!(changed.strings[3], Some(text("--neu")));
        assert!(changed.blocks.iter().any(|b| b.signature == EXPANDED_ICON));
    }

    #[test]
    fn one_without_an_icon_of_its_own_loses_the_tile_again() {
        let mut header = vec![0u8; HEADER];
        header[0] = HEADER as u8;
        header[4..20].copy_from_slice(&CLASS);
        // Text in the old way, one byte per letter, and no end mark.
        header[FLAGS_AT] = 0x4;
        let original = [header, vec![2, 0, b'h', b'i']].concat();
        let plain = Link::read(&original).unwrap();
        assert_eq!(plain.icon(), None);
        let mut tiled = plain.clone();
        assert!(tiled.set_icon(r"C:\NOVA\kachel.ico"));
        assert_eq!(Link::read(&tiled.bytes()).unwrap().icon().as_deref(), Some(r"C:\NOVA\kachel.ico"));
        tiled.icon_like(&plain);
        assert_eq!(tiled.bytes(), original);
    }

    /// The shapes installers write onto the desktop of all accounts, as read from the real files
    /// of EA, Avast, fifine Genie, Epic Games Launcher, Eon Launcher and A Way Out (2026-12-17).
    pub fn installer_shapes() -> Vec<(&'static str, Vec<u8>)> {
        let head = |flags: u32| {
            let mut header = vec![0u8; HEADER];
            header[0] = HEADER as u8;
            header[4..20].copy_from_slice(&CLASS);
            header[FLAGS_AT..FLAGS_AT + 4].copy_from_slice(&flags.to_le_bytes());
            header
        };
        let id_list = [&[4u8, 0][..], &[2, 0, 0, 0]].concat();
        let info = [&12u32.to_le_bytes()[..], &[7; 8]].concat();
        let (relative, folder, description) = (0x8, 0x10, 0x4);
        vec![
            // The program's own icon, once plainly and once with variables, that block first.
            ("Symbol im Programm", [head(HAS_ID_LIST | HAS_LINK_INFO | relative | folder | HAS_ICON | IS_UNICODE | HAS_EXPANDED_ICON), id_list.clone(), info.clone(), text(r"..\..\..\Program Files\EA\EALauncher.exe"), text(r"C:\Program Files\EA\"), text(r"C:\Program Files\EA\EALauncher.exe"), block(EXPANDED_ICON, &[5; 780]), block(0xA000_0005, &[0; 8]), block(0xA000_000B, &[0; 20]), block(0xA000_0003, &[9; 88]), block(0xA000_0009, &[1; 223]), vec![0; 4]].concat()),
            // No icon of its own and no link info, a description in front.
            ("ohne eigenes Symbol", [head(HAS_ID_LIST | description | relative | folder | IS_UNICODE), id_list.clone(), text("Den Epic Games Launcher starten"), text(r"..\..\..\Program Files\Epic Games\Launcher.exe"), text(r"C:\Program Files\Epic Games\"), block(0xA000_0005, &[0; 8]), block(0xA000_000B, &[0; 20]), block(0xA000_0009, &[1; 69]), vec![0; 4]].concat()),
            // Only what it starts and the folder, on another drive, no relative path.
            ("nur das Ziel", [head(HAS_ID_LIST | HAS_LINK_INFO | folder | IS_UNICODE), id_list, info, text(r"E:\AWayOut\Haze1\Binaries\Win64"), block(0xA000_0003, &[9; 88]), block(0xA000_0009, &[1; 61]), vec![0; 4]].concat()),
        ]
    }

    #[test]
    fn takes_the_shortcuts_installers_write_for_all_accounts() {
        let tile = r"C:\ProgramData\NOVA Windows-Look\kachel.ico";
        for (shape, original) in installer_shapes() {
            let before = Link::read(&original).unwrap_or_else(|| panic!("{shape}"));
            assert_eq!(before.bytes(), original, "{shape}");
            let mut tiled = before.clone();
            assert!(tiled.set_icon(tile), "{shape}");
            let tiled = Link::read(&tiled.bytes()).unwrap_or_else(|| panic!("{shape}"));
            assert_eq!(tiled.icon().as_deref(), Some(tile), "{shape}");
            assert_eq!(tiled.flags() & HAS_EXPANDED_ICON, 0, "{shape}: the plain place counts");
            assert!(tiled.blocks.iter().all(|b| b.signature != EXPANDED_ICON), "{shape}");
            assert_eq!((&tiled.target, &tiled.strings[..4]), (&before.target, &before.strings[..4]), "{shape}");
            // Changed meanwhile by an update: its own icon goes back in.
            let mut back = tiled.clone();
            back.icon_like(&before);
            let back = Link::read(&back.bytes()).unwrap_or_else(|| panic!("{shape}"));
            assert_eq!((back.icon(), back.flags()), (before.icon(), before.flags()), "{shape}");
        }
    }

    #[test]
    fn keeps_its_hands_off_what_it_does_not_understand() {
        let whole = sample("");
        assert_eq!(Link::read(b""), None);
        assert_eq!(Link::read(b"[InternetShortcut]\r\nURL=steam://rungameid/10\r\n"), None);
        // Cut off anywhere in the middle (a crash while writing): never half a shortcut. Only
        // without its end mark is it still whole.
        for len in 0..whole.len() {
            let cut = Link::read(&whole[..len]);
            assert!(cut.is_none() || cut.unwrap().bytes() == whole[..len], "{len}");
        }
        assert!(Link::read(&whole[..whole.len() - 10]).is_none());
        let mut link = Link::read(&whole).unwrap();
        assert!(!link.set_icon(&"x".repeat(300)));
        assert_eq!(link.bytes(), whole);
    }
}
