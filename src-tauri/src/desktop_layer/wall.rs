//! Each display's own wallpaper, for the glass of the widgets on it (reading only): the
//! picture, how Windows lays it there, and the colour around it.

use std::path::PathBuf;

use serde::Serialize;

/// Pictures larger than this are not loaded.
const MOST_BYTES: u64 = 40 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WallFit {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
    Tile,
    Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Wallpaper {
    pub picture: Option<PathBuf>,
    pub fit: WallFit,
    /// "#rrggbb"
    pub color: String,
}

impl Wallpaper {
    /// Changes whenever what it shows does.
    pub fn stamp(&self) -> String {
        let file = self.picture.as_deref().map(|path| {
            let changed = std::fs::metadata(path).and_then(|meta| meta.modified()).ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis());
            format!("{}:{changed}", path.display())
        });
        super::prefs::key_of(&format!("{file:?}{:?}{}", self.fit, self.color))
    }

    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let path = self.picture.as_deref().ok_or("Kein Hintergrundbild")?;
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > MOST_BYTES {
            return Err("Das Hintergrundbild ist zu groß.".into());
        }
        std::fs::read(path).map_err(|e| e.to_string())
    }
}

/// The wallpaper of the display with this device path (Windows' own name for it).
#[cfg(windows)]
pub fn read(device: &str) -> Wallpaper {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DWPOS_CENTER, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE};
    let device = device.to_string();
    // COM on a thread of its own: a pool thread may be set up for COM otherwise.
    let asked = std::thread::spawn(move || {
        // SAFETY: COM is set up and torn down on this thread; the string Windows hands out is freed after it was copied.
        unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let found = (|| -> windows::core::Result<Wallpaper> {
                let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
                let picture = desktop.GetWallpaper(&HSTRING::from(device.as_str())).ok().and_then(|raw| {
                    let path = raw.to_string().ok();
                    CoTaskMemFree(Some(raw.0 as *const _));
                    path.filter(|path| !path.is_empty()).map(PathBuf::from)
                });
                let fit = desktop.GetPosition().map_or(WallFit::Fill, |position| match position {
                    p if p == DWPOS_CENTER => WallFit::Center,
                    p if p == DWPOS_FIT => WallFit::Fit,
                    p if p == DWPOS_SPAN => WallFit::Span,
                    p if p == DWPOS_STRETCH => WallFit::Stretch,
                    p if p == DWPOS_TILE => WallFit::Tile,
                    _ => WallFit::Fill,
                });
                let color = desktop.GetBackgroundColor().map_or(0, |c| c.0);
                Ok(Wallpaper { picture, fit, color: hex(color) })
            })();
            if init.is_ok() {
                CoUninitialize();
            }
            found.ok()
        }
    })
    .join()
    .ok()
    .flatten();
    let mut wallpaper = asked.unwrap_or(Wallpaper { picture: None, fit: WallFit::Fill, color: hex(0) });
    // The file was moved or deleted (or a theme gives none by display): Windows' own copy of it.
    if wallpaper.picture.as_deref().is_none_or(|path| !path.is_file()) {
        wallpaper.picture = crate::wallpaper::wallpaper_path();
    }
    wallpaper
}

#[cfg(not(windows))]
pub fn read(_device: &str) -> Wallpaper {
    Wallpaper { picture: None, fit: WallFit::Fill, color: hex(0) }
}

/// Windows' 0x00BBGGRR as CSS writes it.
fn hex(color: u32) -> String {
    format!("#{:02x}{:02x}{:02x}", color & 0xff, (color >> 8) & 0xff, (color >> 16) & 0xff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_the_right_way_round() {
        assert_eq!(hex(0x0020_40ff), "#ff4020");
    }

    #[test]
    fn a_new_picture_or_another_fit_is_a_new_wallpaper() {
        let folder = std::env::temp_dir().join(format!("nova-wall-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a.jpg");
        std::fs::write(&file, b"abc").unwrap();
        let one = Wallpaper { picture: Some(file.clone()), fit: WallFit::Fill, color: "#000000".into() };
        assert_eq!(one.stamp(), one.clone().stamp());
        assert_ne!(one.stamp(), Wallpaper { fit: WallFit::Fit, ..one.clone() }.stamp());
        assert_ne!(one.stamp(), Wallpaper { picture: None, ..one.clone() }.stamp());
        assert_eq!(one.bytes().unwrap(), b"abc");
        assert!(Wallpaper { picture: None, ..one }.bytes().is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Reading only: whatever this PC's wallpaper is, asking for it works.
    #[test]
    fn asks_windows_for_the_wallpaper() {
        let read = read("");
        assert!(read.color.starts_with('#') && read.color.len() == 7);
        assert!(read.picture.is_none_or(|path| path.is_file()));
    }
}
