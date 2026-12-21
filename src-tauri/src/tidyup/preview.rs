//! Small pictures of files for the page: what Windows itself shows for them in Explorer, or
//! their icon when there is nothing to see.

use std::path::Path;

/// Enough for a card at 200 % display scaling.
const EDGE: i32 = 240;
const ICON: i32 = 64;

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// A data URL.
    src: String,
    /// False for a picture of the contents.
    icon: bool,
}

pub fn of(path: &Path) -> Option<Preview> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    // A picture of a file in the cloud would download it.
    if !super::walk::in_the_cloud(super::walk::attributes(&meta)) {
        if let Ok(src) = thumbnail(path) {
            return Some(Preview { src, icon: false });
        }
    }
    crate::shell::icon_data_url(path, ICON).ok().map(|src| Preview { src, icon: true })
}

#[cfg(windows)]
fn thumbnail(path: &Path) -> Result<String, String> {
    use base64::Engine;
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};

    const NONE: &str = "Kein Vorschaubild";
    let (width, height, mut pixels) = crate::shell::with_com(true, || {
        // SAFETY: COM is initialized for the closure; the HBITMAP is ours and deleted below;
        // the pixel buffer is sized for the rows GetDIBits copies.
        unsafe {
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(crate::files::plain_path(path)), None).map_err(|_| NONE.to_string())?;
            let bitmap = factory.GetImage(SIZE { cx: EDGE, cy: EDGE }, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).map_err(|_| NONE.to_string())?;
            let mut about = BITMAP::default();
            let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut about as *mut BITMAP as *mut c_void));
            let (width, height) = (about.bmWidth, about.bmHeight.abs());
            if read == 0 || width <= 0 || height <= 0 || width > 4096 || height > 4096 {
                let _ = DeleteObject(bitmap.into());
                return Err(NONE.to_string());
            }
            let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap.into());
            if lines == 0 {
                return Err(NONE.to_string());
            }
            Ok((width as u32, height as u32, pixels))
        }
    })?;
    crate::shell::bgra_premultiplied_to_rgba(&mut pixels);
    let base64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    // A logo on a transparent ground would turn black as a JPEG.
    if pixels.as_chunks::<4>().0.iter().any(|px| px[3] != 255) {
        return Ok(format!("data:image/png;base64,{}", base64(&crate::shell::encode_png(width, height, &pixels)?)));
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 82).encode(&pixels, width as u16, height as u16, jpeg_encoder::ColorType::Rgba).map_err(|e| e.to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", base64(&out)))
}

#[cfg(not(windows))]
fn thumbnail(_: &Path) -> Result<String, String> {
    Err("Vorschaubilder brauchen Windows".into())
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::{folder, write};
    use super::*;

    #[test]
    fn shows_a_picture_and_falls_back_to_the_icon() {
        let dir = folder("preview");
        let pixels: Vec<u8> = (0..40 * 30).flat_map(|_| [200u8, 40, 40, 255]).collect();
        let picture = write(&dir.join("rot.png"), &crate::shell::encode_png(40, 30, &pixels).unwrap());
        let shown = of(&picture).unwrap();
        assert!(shown.src.starts_with("data:image/"));
        let unknown = write(&dir.join("daten.novatest"), b"nichts zu sehen");
        assert!(of(&unknown).unwrap().icon);
        assert_eq!(of(&dir.join("weg.png")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
