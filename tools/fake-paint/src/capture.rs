//! Pictures of the screen, as `src-tauri/src/capture.rs` takes them, without NOVA's own windows:
//! there are none here.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry;

impl Geometry {
    pub fn to_screen(self, _: f64, _: f64) -> Option<(i32, i32)> {
        None
    }
}

pub fn last_geometry() -> Option<Geometry> {
    None
}

pub struct Screenshot {
    pub mime: &'static str,
    pub data: String,
}

pub fn capture_as(_: i32, _: i32, _: i32, _: i32, _: u32, _: u32, _: &str) -> Result<Screenshot, String> {
    Err("nobody looks at it here".into())
}

pub fn leave_out_all_of_nova() {}

/// Averages blocks of pixels so the longest edge is at most `max_edge`.
pub fn downscale(rgba: &[u8], width: u32, height: u32, max_edge: u32) -> (Vec<u8>, u32, u32) {
    let longest = width.max(height);
    if longest <= max_edge || width == 0 || height == 0 {
        return (rgba.to_vec(), width, height);
    }
    let fitted = |edge: u32| ((f64::from(edge) * f64::from(max_edge) / f64::from(longest)).round() as u32).max(1);
    let (to_width, to_height) = (fitted(width), fitted(height));
    // The pixels that one of the small picture is made of.
    let block = |at: u32, to: u32, from: u32| {
        let start = (u64::from(at) * u64::from(from) / u64::from(to)) as u32;
        let end = (u64::from(at + 1) * u64::from(from) / u64::from(to)) as u32;
        start..end.max(start + 1).min(from)
    };
    let mut out = Vec::with_capacity((to_width * to_height * 4) as usize);
    for (row, column) in (0..to_height).flat_map(|row| (0..to_width).map(move |column| (row, column))) {
        let (rows, columns) = (block(row, to_height, height), block(column, to_width, width));
        let mut sum = [0u32; 4];
        for y in rows.clone() {
            for x in columns.clone() {
                let i = ((y * width + x) * 4) as usize;
                (0..4).for_each(|c| sum[c] += u32::from(rgba[i + c]));
            }
        }
        let count = (rows.len() * columns.len()) as u32;
        out.extend(sum.map(|c| (c / count) as u8));
    }
    (out, to_width, to_height)
}

#[cfg(not(windows))]
pub fn grab(_: i32, _: i32, _: i32, _: i32) -> Result<Vec<u8>, String> {
    Err("no screen here".into())
}

/// The pixels (RGBA) of a part of the screen.
#[cfg(windows)]
pub fn grab(x: i32, y: i32, width: i32, height: i32) -> Result<Vec<u8>, String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };
    if width <= 0 || height <= 0 {
        return Err("no size".into());
    }
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    // SAFETY: every GDI object created here is released again; the buffer holds width × height pixels.
    let lines = unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let previous = SelectObject(memory, bitmap.into());
        let copied = BitBlt(memory, 0, 0, width, height, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
        SelectObject(memory, previous);
        let lines = GetDIBits(memory, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        copied.map_err(|e| e.to_string())?;
        lines
    };
    if lines != height {
        return Err("no picture".into());
    }
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(pixels)
}
