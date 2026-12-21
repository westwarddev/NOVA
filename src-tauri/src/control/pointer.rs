//! NOVA's own mouse pointer: while NOVA works the PC, the pointer is a black arrow with a thick
//! white rim and a small ring at its tip, so it is plain to see whose hand is on the mouse.
//!
//! - Windows' own pointers are replaced (`SetSystemCursor`): no lag, on every screen. A program
//!   may bring its own over its canvas (Paint's brush, a drawing program's cross); there a small
//!   click-through window carries NOVA's pointer along.
//! - It lasts only while NOVA works (`show` … `hide`). Windows' pointers come back from the
//!   user's settings, never from a copy, so whatever they chose is what returns. If NOVA dies in
//!   between, its guard process gives them back (`dock::guard`), or the next start of NOVA does.

use tauri::{AppHandle, Runtime};

/// The picture's edge, and where the tip is in it (logical pixels).
const EDGE: f32 = 44.0;
const TIP: (f32, f32) = (12.9, 13.9);
/// The arrow before its corners are rounded: tip, right, notch, bottom.
const ARROW: [(f32, f32); 4] = [(17.2, 18.2), (33.0, 25.0), (26.4, 28.4), (22.6, 35.2)];
const ROUND: f32 = 3.1;
const RIM: f32 = 2.9;
const RING: (f32, f32, f32) = (11.4, 11.6, 7.4);

/// NOVA works the PC now. Does nothing while the pointer is NOVA's already.
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(windows)]
    win::show(app);
    let _ = app;
}

/// The mouse is the user's again.
pub fn hide() {
    #[cfg(windows)]
    win::hide();
}

/// Windows' pointers as the user has them, after a NOVA that ended without giving them back.
pub fn give_back() {
    #[cfg(windows)]
    win::restore();
}

/// NOVA starts: an earlier one that died together with its guard may have left its pointer.
pub fn init<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(windows)]
    win::init(app);
    let _ = app;
}

/// Distance to the edge of a polygon, negative inside.
fn polygon(p: (f32, f32), points: &[(f32, f32)]) -> f32 {
    let dot = |a: (f32, f32), b: (f32, f32)| a.0 * b.0 + a.1 * b.1;
    let mut nearest = f32::MAX;
    let mut sign = 1.0;
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + points.len() - 1) % points.len()]);
        let edge = (b.0 - a.0, b.1 - a.1);
        let to = (p.0 - a.0, p.1 - a.1);
        let along = (dot(to, edge) / dot(edge, edge)).clamp(0.0, 1.0);
        let off = (to.0 - edge.0 * along, to.1 - edge.1 * along);
        nearest = nearest.min(dot(off, off));
        let (above, below, left) = (p.1 >= a.1, p.1 < b.1, edge.0 * to.1 > edge.1 * to.0);
        if (above && below && left) || (!above && !below && !left) {
            sign = -sign;
        }
    }
    sign * nearest.sqrt()
}

/// One straight-alpha RGBA layer over what is there.
fn over(under: [f32; 4], colour: [f32; 3], alpha: f32) -> [f32; 4] {
    let alpha = alpha.clamp(0.0, 1.0);
    let all = alpha + under[3] * (1.0 - alpha);
    if all <= 0.0 {
        return [0.0; 4];
    }
    let mix = |i: usize| (colour[i] * alpha + under[i] * under[3] * (1.0 - alpha)) / all;
    [mix(0), mix(1), mix(2), all]
}

/// The pointer as straight-alpha RGBA at `scale`: pixels, edge, and the tip in it.
fn picture(scale: f32) -> (Vec<u8>, i32, (i32, i32)) {
    let edge = (EDGE * scale).round() as i32;
    let mut out = Vec::with_capacity((edge * edge * 4) as usize);
    // One pixel of the picture in logical pixels: how soft an edge is.
    let soft = 1.0 / scale;
    let cover = |distance: f32| (0.5 - distance / soft).clamp(0.0, 1.0);
    for y in 0..edge {
        for x in 0..edge {
            let p = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            let arrow = polygon(p, &ARROW) - ROUND;
            let fallen = polygon((p.0 - 0.4, p.1 - 1.6), &ARROW) - ROUND - RIM;
            let ring = ((p.0 - RING.0).hypot(p.1 - RING.1) - RING.2).abs();
            let mut pixel = [0.0; 4];
            // The ring, with a hint of dark around it so it also shows on white.
            pixel = over(pixel, [0.0, 0.0, 0.0], 0.10 * (1.0 - (ring - 1.0) / 2.0).clamp(0.0, 1.0));
            pixel = over(pixel, [1.0, 1.0, 1.0], 0.72 * cover(ring - 1.0));
            let shadow = (1.0 - fallen / 3.6).clamp(0.0, 1.0);
            pixel = over(pixel, [0.0, 0.0, 0.0], 0.30 * shadow * shadow);
            pixel = over(pixel, [1.0, 1.0, 1.0], cover(arrow - RIM));
            pixel = over(pixel, [0.035, 0.04, 0.055], cover(arrow));
            out.extend(pixel.map(|v| (v * 255.0).round() as u8));
        }
    }
    (out, edge, ((TIP.0 * scale).round() as i32, (TIP.1 * scale).round() as i32))
}

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    use tauri::{AppHandle, Manager, Runtime};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CopyIcon, CreateIconIndirect, CreateWindowExW, DestroyCursor, DestroyWindow, DispatchMessageW, GetCursorInfo, LoadCursorW, PeekMessageW, SetSystemCursor, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage, UpdateLayeredWindow,
        CURSORINFO, CURSOR_SHOWING, HCURSOR, HICON, HWND_TOPMOST, ICONINFO, MSG, PM_REMOVE, SPI_SETCURSORS, SWP_NOACTIVATE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_CURSOR_ID, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    use crate::dock::guard::{self, Part};
    use crate::storage::{kv_get, kv_set, Database};

    /// Every pointer Windows shows by itself (OCR_*): arrow, text, wait, cross, up, the sizes, no, hand, starting, help.
    const POINTERS: [u32; 14] = [32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649, 32650, 32651];
    /// Set while Windows' pointers are NOVA's.
    const KEY: &str = "nova.control.pointer";
    /// How often NOVA looks whether a program shows a pointer of its own.
    const TICK: Duration = Duration::from_millis(8);

    static WANTED: AtomicBool = AtomicBool::new(false);
    /// The thread that has the pointer. One at a time: the next waits for it to be done.
    static THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

    fn note<R: Runtime>(app: &AppHandle<R>, on: bool) {
        if let Some(db) = app.try_state::<Database>() {
            let _ = db.with(|c| kv_set(c, KEY, if on { "1" } else { "0" }));
        }
    }

    pub fn init<R: Runtime>(app: &AppHandle<R>) {
        let left = app.try_state::<Database>().and_then(|db| db.with(|c| kv_get(c, KEY)).ok().flatten());
        if left.as_deref() == Some("1") {
            restore();
            note(app, false);
        }
    }

    pub fn show<R: Runtime>(app: &AppHandle<R>) {
        if WANTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut thread = THREAD.lock().unwrap_or_else(|p| p.into_inner());
        let before = thread.take();
        let app = app.clone();
        *thread = std::thread::Builder::new()
            .name("nova-pointer".into())
            .spawn(move || {
                if let Some(before) = before {
                    let _ = before.join();
                }
                if WANTED.load(Ordering::SeqCst) {
                    guard::need(Part::Pointer);
                    note(&app, true);
                    carry(super::super::input::cursor().map_or(1.0, |(x, y)| super::super::overlay::scale_at(&app, x, y)));
                    restore();
                    note(&app, false);
                    guard::done(Part::Pointer);
                }
            })
            .ok();
    }

    pub fn hide() {
        WANTED.store(false, Ordering::SeqCst);
    }

    /// Windows' pointers as the user has them set.
    pub fn restore() {
        // SAFETY: reloads the pointers from the user's settings; no memory is passed.
        let _ = unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    }

    /// A top-down 32-bit bitmap with these RGBA pixels, `premultiplied` for layered windows.
    unsafe fn bitmap(rgba: &[u8], edge: i32, premultiplied: bool) -> Option<HBITMAP> {
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: edge, biHeight: -edge, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        // SAFETY: Windows allocates edge × edge 32-bit pixels, which is what `rgba` holds.
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), rgba.len());
            for (to, from) in pixels.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
                let part = |v: u8| if premultiplied { (u32::from(v) * u32::from(from[3]) / 255) as u8 } else { v };
                to.copy_from_slice(&[part(from[2]), part(from[1]), part(from[0]), from[3]]);
            }
            Some(bitmap)
        }
    }

    unsafe fn cursor(rgba: &[u8], edge: i32, tip: (i32, i32)) -> Option<HICON> {
        // SAFETY: the bitmaps are copied by Windows and released here.
        unsafe {
            let colour = bitmap(rgba, edge, false)?;
            // All ones, ignored where the colour has alpha.
            let mask_bits = vec![0xffu8; (edge as usize).div_ceil(16) * 2 * edge as usize];
            let mask = CreateBitmap(edge, edge, 1, 1, Some(mask_bits.as_ptr().cast()));
            let icon = CreateIconIndirect(&ICONINFO { fIcon: false.into(), xHotspot: tip.0 as u32, yHotspot: tip.1 as u32, hbmMask: mask, hbmColor: colour });
            let _ = DeleteObject(mask.into());
            let _ = DeleteObject(colour.into());
            icon.ok()
        }
    }

    /// The small window that carries the pointer where a program shows its own.
    struct Carrier {
        window: HWND,
        shown: bool,
        at: (i32, i32),
        tip: (i32, i32),
    }

    impl Carrier {
        unsafe fn new(rgba: &[u8], edge: i32, tip: (i32, i32)) -> Option<Self> {
            // SAFETY: NOVA's own window on this thread; every GDI object is released.
            unsafe {
                let module = GetModuleHandleW(None).ok()?;
                let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
                let window = CreateWindowExW(style, w!("Static"), w!(""), WS_POPUP, 0, 0, edge, edge, None, None, Some(module.into()), None).ok()?;
                // NOVA's pictures of the screen show what is under it.
                let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
                let picture = bitmap(rgba, edge, true);
                if let Some(picture) = picture {
                    let screen = GetDC(None);
                    let memory = CreateCompatibleDC(Some(screen));
                    let previous = SelectObject(memory, picture.into());
                    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                    let _ = UpdateLayeredWindow(window, None, None, Some(&SIZE { cx: edge, cy: edge }), Some(memory), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
                    SelectObject(memory, previous);
                    let _ = DeleteDC(memory);
                    ReleaseDC(None, screen);
                    let _ = DeleteObject(picture.into());
                }
                Some(Self { window, shown: false, at: (i32::MIN, i32::MIN), tip })
            }
        }

        /// At this point of the screen, or nowhere.
        unsafe fn go(&mut self, to: Option<(i32, i32)>) {
            // SAFETY: NOVA's own window.
            unsafe {
                if let Some(to) = to.filter(|to| *to != self.at) {
                    self.at = to;
                    let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), to.0 - self.tip.0, to.1 - self.tip.1, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                }
                if to.is_some() != self.shown {
                    self.shown = to.is_some();
                    let _ = ShowWindow(self.window, if self.shown { SW_SHOWNOACTIVATE } else { SW_HIDE });
                }
            }
        }
    }

    impl Drop for Carrier {
        fn drop(&mut self) {
            // SAFETY: made by this thread.
            let _ = unsafe { DestroyWindow(self.window) };
        }
    }

    /// Puts NOVA's pointer in the place of Windows' and carries it along until `hide`.
    fn carry(scale: f64) {
        let (rgba, edge, tip) = super::picture(scale.clamp(1.0, 4.0) as f32);
        // SAFETY (whole block): cursors made here go to Windows (`SetSystemCursor` takes them) or
        // are destroyed; shared cursors from `LoadCursorW` belong to Windows.
        unsafe {
            let Some(ours) = cursor(&rgba, edge, tip) else { return };
            for id in POINTERS {
                if let Ok(copy) = CopyIcon(ours) {
                    let _ = SetSystemCursor(HCURSOR(copy.0), SYSTEM_CURSOR_ID(id));
                }
            }
            let _ = DestroyCursor(HCURSOR(ours.0));
            // What Windows shows by itself is NOVA's now; anything else is a program's own.
            let windows: Vec<HCURSOR> = POINTERS.iter().filter_map(|id| LoadCursorW(None, PCWSTR(*id as usize as *const u16)).ok()).collect();
            let mut carrier = Carrier::new(&rgba, edge, tip);
            while WANTED.load(Ordering::SeqCst) {
                if let Some(carrier) = &mut carrier {
                    let mut now = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
                    let its_own = GetCursorInfo(&mut now).is_ok() && now.flags == CURSOR_SHOWING && !windows.contains(&now.hCursor);
                    carrier.go(its_own.then_some((now.ptScreenPos.x, now.ptScreenPos.y)));
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, Some(carrier.window), 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                std::thread::sleep(TICK);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The real pointer on this PC for a few seconds, then back to the user's:
        /// `cargo test --lib real_pointer -- --ignored --test-threads=1`.
        #[test]
        #[ignore]
        fn real_pointer_comes_and_goes() {
            use windows::Win32::UI::WindowsAndMessaging::GetIconInfo;
            let arrow = || {
                let mut info = ICONINFO::default();
                // SAFETY: valid out pointer; the bitmaps are released.
                unsafe {
                    GetIconInfo(HICON(LoadCursorW(None, PCWSTR(32512 as *const u16)).unwrap().0), &mut info).unwrap();
                    let _ = DeleteObject(info.hbmMask.into());
                    let _ = DeleteObject(info.hbmColor.into());
                }
                (info.xHotspot, info.yHotspot)
            };
            let before = arrow();
            WANTED.store(true, Ordering::SeqCst);
            let thread = std::thread::spawn(|| carry(1.0));
            std::thread::sleep(Duration::from_secs(3));
            let during = arrow();
            WANTED.store(false, Ordering::SeqCst);
            thread.join().unwrap();
            restore();
            println!("hotspot before {before:?}, during {during:?}, after {:?}", arrow());
            assert_eq!(during, (13, 14));
            assert_eq!(arrow(), before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_points_up_left_with_a_white_rim() {
        for scale in [1.0, 1.5, 2.0] {
            let (rgba, edge, tip) = picture(scale);
            assert_eq!(rgba.len(), (edge * edge * 4) as usize);
            let at = |x: f32, y: f32| {
                let i = (((y * scale) as i32 * edge + (x * scale) as i32) * 4) as usize;
                (rgba[i], rgba[i + 3])
            };
            assert!(at(22.0, 24.0).0 < 20 && at(22.0, 24.0).1 == 255, "black inside");
            assert!(at(37.6, 25.2).0 > 240, "white around it");
            assert_eq!(at(42.5, 1.5).1, 0, "nothing in the far corner");
            assert!(tip.0 < edge / 2 && tip.1 < edge / 2);
            // The tip itself belongs to the arrow, not to empty space.
            let i = ((tip.1 + 1) * edge + tip.0 + 1) as usize * 4;
            assert!(rgba[i + 3] > 120, "the tip is drawn at {scale}");
        }
    }

    /// Writes the pointer as a PNG to look at: `NOVA_POINTER_OUT=<file> cargo test --lib pointer_picture -- --ignored`.
    #[test]
    #[ignore]
    fn pointer_picture() {
        let (rgba, edge, _) = picture(6.0);
        std::fs::write(std::env::var("NOVA_POINTER_OUT").unwrap(), crate::shell::encode_png(edge as u32, edge as u32, &rgba).unwrap()).unwrap();
    }
}
