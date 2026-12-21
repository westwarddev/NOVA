//! Where the logos come from: Windows' own list of icons, so it is exactly the picture the
//! desktop shows, only without the shortcut arrow.

use std::path::Path;

use super::picture::Picture;

/// The icon Explorer shows for a file or folder, in its largest size. COM has to be running on
/// this thread (`shell::with_com`).
///
/// One question at a time, and asked again before it counts as "has none": when several threads
/// ask at once, Windows now and then hands out nothing for an icon it has.
#[cfg(windows)]
pub fn of_file(path: &Path) -> Option<Picture> {
    static ASKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ASKING.lock().unwrap_or_else(|p| p.into_inner());
    (0..4).find_map(|attempt| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(25 * attempt));
        }
        ask(path)
    })
}

#[cfg(windows)]
fn ask(path: &Path) -> Option<Picture> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
    use windows::Win32::UI::Shell::{SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_SYSICONINDEX, SHIL_JUMBO};

    // SAFETY: plain calls with a struct of the size passed; the icon is destroyed in `of_icon`.
    unsafe {
        let mut info = SHFILEINFOW::default();
        if SHGetFileInfoW(&HSTRING::from(path.as_os_str()), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX) == 0 {
            return None;
        }
        let list: IImageList = SHGetImageList(SHIL_JUMBO as i32).ok()?;
        of_icon(list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?)
    }
}

/// An icon by its place, the way Windows writes it: `C:\Windows\System32\imageres.dll,-55`.
#[cfg(windows)]
pub fn of_place(place: &str) -> Option<Picture> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::SHDefExtractIconW;
    use windows::Win32::UI::WindowsAndMessaging::HICON;

    let (file, index) = split_place(place);
    let mut icon = HICON::default();
    // SAFETY: `icon` receives one icon of 256 pixels, destroyed in `of_icon`.
    unsafe {
        SHDefExtractIconW(&HSTRING::from(expanded(file)), index, 0, Some(&mut icon), None, 256).ok().ok()?;
        (!icon.is_invalid()).then(|| of_icon(icon)).flatten()
    }
}

/// "file,number"; without a number it is the first icon.
pub fn split_place(place: &str) -> (&str, i32) {
    match place.rsplit_once(',') {
        Some((file, index)) => index.trim().parse().map_or((place, 0), |index| (file.trim().trim_matches('"'), index)),
        None => (place.trim().trim_matches('"'), 0),
    }
}

/// Fills in variables like %SystemRoot%; unknown ones stay as they are.
pub fn expanded(text: &str) -> String {
    let mut parts = text.split('%');
    let mut out = parts.next().unwrap_or_default().to_string();
    // Every second part stands between two percent signs, unless the last one has no partner.
    while let Some(name) = parts.next() {
        match parts.next() {
            Some(after) => {
                out.push_str(&std::env::var(name).unwrap_or_else(|_| format!("%{name}%")));
                out.push_str(after);
            }
            None => {
                out.push('%');
                out.push_str(name);
            }
        }
    }
    out
}

/// Reads an icon's pixels and destroys it.
#[cfg(windows)]
unsafe fn of_icon(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Picture> {
    use windows::Win32::Graphics::Gdi::DeleteObject;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
    let mut parts = ICONINFO::default();
    let got = GetIconInfo(icon, &mut parts).is_ok();
    let _ = DestroyIcon(icon);
    if !got {
        return None;
    }
    let colors = pixels(parts.hbmColor);
    let mask = pixels(parts.hbmMask);
    let _ = DeleteObject(parts.hbmColor.into());
    let _ = DeleteObject(parts.hbmMask.into());
    let (width, height, mut colors) = colors?;
    with_opacity(&mut colors, mask.map(|(_, _, mask)| mask).as_deref());
    Some(Picture::from_rgba(width, height, &colors))
}

/// Windows' BGRA to RGBA with plain opacity. Old icons have no opacity at all, only a mask
/// (white: see-through); and some lists hand colors out already multiplied.
fn with_opacity(pixels: &mut [u8], mask: Option<&[u8]>) {
    let px = pixels.as_chunks_mut::<4>().0;
    let opaque_unknown = px.iter().all(|px| px[3] == 0);
    if opaque_unknown {
        for (at, px) in px.iter_mut().enumerate() {
            let hidden = mask.and_then(|mask| mask.get(at * 4)).is_some_and(|m| *m > 127);
            px[3] = if hidden { 0 } else { 255 };
        }
    }
    let multiplied = !opaque_unknown && px.iter().all(|px| px[..3].iter().all(|c| *c <= px[3].saturating_add(1)));
    for px in px.iter_mut() {
        px.swap(0, 2);
        if multiplied && px[3] > 0 {
            let alpha = u32::from(px[3]);
            px[..3].iter_mut().for_each(|c| *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8);
        }
    }
}

/// A bitmap's pixels from the top down, four bytes each.
#[cfg(windows)]
unsafe fn pixels(bitmap: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
    let mut about = BITMAP::default();
    if bitmap.is_invalid() || GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast())) == 0 {
        return None;
    }
    let (width, height) = (about.bmWidth, about.bmHeight.abs());
    if !(1..=1024).contains(&width) || !(1..=2048).contains(&height) {
        return None;
    }
    // Rows from the top down: a negative height.
    let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
    let mut out = vec![0u8; (width * height * 4) as usize];
    let dc = CreateCompatibleDC(None);
    let lines = GetDIBits(dc, bitmap, 0, height as u32, Some(out.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    (lines != 0).then_some((width as usize, height as usize, out))
}

#[cfg(not(windows))]
pub fn of_file(_path: &Path) -> Option<Picture> {
    None
}

#[cfg(not(windows))]
pub fn of_place(_place: &str) -> Option<Picture> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_place_of_an_icon() {
        assert_eq!(split_place(r"%SystemRoot%\System32\imageres.dll,-55"), (r"%SystemRoot%\System32\imageres.dll", -55));
        assert_eq!(split_place(r#""C:\a, b\x.ico",3"#), (r"C:\a, b\x.ico", 3));
        assert_eq!(split_place(r"C:\a, b\x.ico"), (r"C:\a, b\x.ico", 0));
    }

    #[test]
    fn fills_in_variables() {
        let windir = std::env::var("windir").unwrap_or_default();
        assert_eq!(expanded(r"%windir%\System32\a.dll"), format!(r"{windir}\System32\a.dll"));
        assert_eq!(expanded("100% sicher"), "100% sicher");
        assert_eq!(expanded("%gibt-es-nicht% da"), "%gibt-es-nicht% da");
        assert_eq!(expanded("ohne"), "ohne");
    }

    #[test]
    fn old_icons_take_their_mask() {
        let mut old = vec![10, 20, 30, 0, 40, 50, 60, 0];
        with_opacity(&mut old, Some(&[0, 0, 0, 0, 255, 255, 255, 0]));
        assert_eq!(old, [30, 20, 10, 255, 60, 50, 40, 0]);
        // Half see-through red, once plain and once multiplied already.
        let mut plain = vec![0, 0, 255, 128];
        with_opacity(&mut plain, None);
        assert_eq!(plain, [255, 0, 0, 128]);
        let mut multiplied = vec![0, 0, 128, 128];
        with_opacity(&mut multiplied, None);
        assert_eq!(multiplied, [255, 0, 0, 128]);
    }

    #[cfg(windows)]
    #[test]
    fn windows_hands_out_its_icons() {
        let windir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap());
        let (folder, bin) = crate::shell::with_com(true, || Ok((of_file(&windir), of_place(r"%SystemRoot%\System32\imageres.dll,-55")))).unwrap();
        for picture in [folder.unwrap(), bin.unwrap()] {
            let share = picture.trimmed().pixels.iter().filter(|px| px[3] > 0.5).count();
            assert!(picture.size == 256 && share > 1000, "{} {share}", picture.size);
        }
        assert_eq!(of_place(r"C:\gibt\es\nicht.dll,3"), None);
    }
}
