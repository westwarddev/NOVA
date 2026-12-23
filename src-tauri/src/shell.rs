//! Thin wrappers over Windows shell APIs: opening items with their default
//! handler, revealing them in Explorer, and rendering their icons.
//!
//! Callers are responsible for only passing paths that came from a trusted
//! source (scanned Start menu entries, files the user picked or listed).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The same place again this soon is the same request: Explorer stays as it is.
const SAME_PLACE: Duration = Duration::from_secs(5);
/// Explorer windows NOVA opens within `WINDOW_SPAN`; whatever is asking for more
/// has gone wrong, and nobody can close a hundred windows.
const MOST_WINDOWS: usize = 6;
const WINDOW_SPAN: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq)]
enum Explorer {
    Open,
    AlreadyOpen,
    TooMany,
}

/// What this request for an Explorer window should do, given the recent ones.
fn explorer_request(recent: &mut Vec<(Instant, PathBuf)>, now: Instant, path: &Path) -> Explorer {
    recent.retain(|(at, _)| now.duration_since(*at) < WINDOW_SPAN);
    if recent.iter().any(|(at, place)| place == path && now.duration_since(*at) < SAME_PLACE) {
        return Explorer::AlreadyOpen;
    }
    if recent.len() >= MOST_WINDOWS {
        return Explorer::TooMany;
    }
    recent.push((now, path.to_path_buf()));
    Explorer::Open
}

/// False when the window shouldn't open (it just did); an error when too many did.
/// Every way NOVA opens Explorer goes through here.
fn explorer_allowed(path: &Path) -> Result<bool, String> {
    static RECENT: Mutex<Vec<(Instant, PathBuf)>> = Mutex::new(Vec::new());
    match explorer_request(&mut RECENT.lock().unwrap_or_else(|p| p.into_inner()), Instant::now(), path) {
        Explorer::Open => Ok(true),
        Explorer::AlreadyOpen => Ok(false),
        Explorer::TooMany => Err("Der Explorer wurde gerade mehrmals geöffnet, darum öffnet NOVA keine weiteren Fenster".into()),
    }
}

/// A folder, or a shortcut to Explorer itself.
fn opens_explorer(path: &Path) -> bool {
    path.is_dir() || path.file_stem().is_some_and(|name| name.to_string_lossy().to_lowercase().contains("explorer"))
}

/// Runs `f` with COM initialized on the current (blocking-pool) thread.
#[cfg(windows)]
pub fn with_com<T>(apartment_threaded: bool, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
    // SAFETY: balanced with CoUninitialize below whenever initialization succeeded
    // (including S_FALSE, "already initialized on this thread").
    let hr = unsafe { CoInitializeEx(None, if apartment_threaded { COINIT_APARTMENTTHREADED } else { COINIT_MULTITHREADED }) };
    let result = f();
    if hr.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

static OPENED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Windows says at once that something was started; its window comes seconds later.
#[cfg(windows)]
fn just_opened() {
    *OPENED.lock().unwrap_or_else(|p| p.into_inner()) = Some(std::time::Instant::now());
}

/// Whether NOVA opened something within this time, so that its window may still be on the way.
pub fn opened_within(time: std::time::Duration) -> bool {
    OPENED.lock().unwrap_or_else(|p| p.into_inner()).is_some_and(|at| at.elapsed() < time)
}

/// As `with_com(true, …)`, also from a thread that has the other kind of COM already, as NOVA
/// Live's have: Windows' shell and what hooks into it may need this one, so there `f` gets a thread
/// of its own.
#[cfg(windows)]
pub fn in_shell<T: Send>(f: impl FnOnce() -> Result<T, String> + Send) -> Result<T, String> {
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    // SAFETY: balanced with CoUninitialize whenever initialization succeeded.
    let other_kind = unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if hr.is_ok() {
            CoUninitialize();
        }
        hr == RPC_E_CHANGED_MODE
    };
    if !other_kind {
        return with_com(true, f);
    }
    std::thread::scope(|threads| threads.spawn(|| with_com(true, f)).join()).unwrap_or_else(|_| Err("Das ist abgestürzt".into()))
}

/// Windows' administrator question got a no: trying again would only ask again.
pub const DECLINED: &str = "Die Nachfrage von Windows wurde abgelehnt, darum ist nichts gestartet";

/// Hands `target` to Windows as a double click would. The error is Windows' number for it.
#[cfg(windows)]
fn execute(target: &windows::core::HSTRING, arguments: &str) -> Result<(), u32> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // Nobody clicked: Windows would leave what opens behind the window in front, blinking.
    if crate::nova_live::on() {
        may_come_up();
    }
    let arguments = HSTRING::from(arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // These threads have no message loop, and some end right after this: Windows has to be done by then.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(target.as_ptr()),
        lpParameters: if arguments.is_empty() { PCWSTR::null() } else { PCWSTR(arguments.as_ptr()) },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` and the strings it points to live for the whole call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|error| error.code().0 as u32 & 0xFFFF)?;
    just_opened();
    Ok(())
}

/// ERROR_CANCELLED: a no to Windows' administrator question.
#[cfg(windows)]
const CANCELLED: u32 = 1223;

/// Windows lets the program bring something up that gave the last input, and it may pass that on:
/// NOVA gives one, a mouse move by nothing.
#[cfg(windows)]
fn may_come_up() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT};
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
    let nothing = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwExtraInfo: crate::control::input::NOVA_INPUT, ..Default::default() } } };
    // SAFETY: one well-formed event, and a permission that ends with the next input.
    unsafe {
        SendInput(&[nothing], std::mem::size_of::<INPUT>() as i32);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Opens a file, folder, shortcut or app with its registered handler.
#[cfg(windows)]
pub fn open_path(path: &Path) -> Result<(), String> {
    // Store apps have no file to check: see `apps::packaged_apps`.
    if !path.starts_with(crate::apps::PACKAGED_PREFIX) && !path.exists() {
        return Err(format!("{} gibt es nicht mehr", path.display()));
    }
    if opens_explorer(path) && !explorer_allowed(path)? {
        return Ok(());
    }
    in_shell(|| {
        execute(&windows::core::HSTRING::from(path.as_os_str()), "").map_err(|code| match code {
            CANCELLED => DECLINED.into(),
            code => format!("Windows konnte „{}“ nicht öffnen (Fehler {code})", path.display()),
        })
    })
}

/// Opens an already validated http(s) URL in the default browser.
#[cfg(windows)]
pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Es gehen nur Links ins Web".into());
    }
    shell_open(url)
}

/// The Microsoft Store, at its start page or a search (NOVA Live): only its own links.
#[cfg(windows)]
pub fn open_store(url: &str) -> Result<(), String> {
    if !(url == "ms-windows-store://home" || url.starts_with("ms-windows-store://search/?query=")) {
        return Err("Das ist kein Link in den Microsoft Store".into());
    }
    shell_open(url)
}

#[cfg(windows)]
fn shell_open(url: &str) -> Result<(), String> {
    in_shell(|| execute(&windows::core::HSTRING::from(url), "").map_err(|_| "Windows konnte den Link nicht öffnen".into()))
}

#[cfg(not(windows))]
pub fn open_store(_url: &str) -> Result<(), String> {
    Err("Den Microsoft Store gibt es nur unter Windows".into())
}

#[cfg(not(windows))]
pub fn open_url(_url: &str) -> Result<(), String> {
    Err("Links öffnen geht nur unter Windows".into())
}

/// Opens one of Windows' own pages by its fixed link (never one that came from outside).
#[cfg(windows)]
pub fn open_system_link(link: &'static str) -> Result<(), String> {
    run_program(link, "")
}

#[cfg(not(windows))]
pub fn open_system_link(_link: &'static str) -> Result<(), String> {
    Err("Das geht nur unter Windows".into())
}

/// A link to Spotify or a game launcher NOVA built itself, with its parts encoded by `encode_query`.
pub fn open_system_link_owned(link: &str) -> Result<(), String> {
    if !["spotify:", "steam://rungameid/", "com.epicgames.launcher://apps/"].iter().any(|start| link.starts_with(start)) {
        return Err("So lassen sich nur Links zu Spotify und zu Spiele-Launchern öffnen".into());
    }
    run_program(link, "")
}

/// Starts a program the way Explorer would, so one that needs administrator
/// rights gets Windows' prompt. Doesn't wait for it.
#[cfg(windows)]
pub fn run_program(program: &str, arguments: &str) -> Result<(), String> {
    in_shell(|| {
        execute(&windows::core::HSTRING::from(program), arguments).map_err(|code| match code {
            CANCELLED => DECLINED.into(),
            code => format!("Windows konnte das nicht starten (Fehler {code})"),
        })
    })
}

#[cfg(not(windows))]
pub fn run_program(_program: &str, _arguments: &str) -> Result<(), String> {
    Err("Das geht nur unter Windows".into())
}

/// Percent-encodes a search so it stays one harmless part of a link.
pub fn encode_query(query: &str) -> String {
    url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>().replace('+', "%20")
}

/// Opens Spotify's search in the app, or on the web when the app isn't installed.
/// Returns whether the app took it.
#[cfg(windows)]
pub fn open_spotify_search(query: &str) -> Result<bool, String> {
    let encoded = encode_query(query);
    let link = format!("spotify:search:{encoded}");
    let opened = in_shell(|| {
        Ok(execute(&windows::core::HSTRING::from(link.as_str()), "").is_ok())
    })?;
    if !opened {
        open_url(&format!("https://open.spotify.com/search/{encoded}"))?;
    }
    Ok(opened)
}

#[cfg(not(windows))]
pub fn open_spotify_search(_query: &str) -> Result<bool, String> {
    Err("Spotify öffnen geht nur unter Windows".into())
}

/// Opens Explorer with the item selected.
#[cfg(windows)]
pub fn reveal_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} gibt es nicht mehr", path.display()));
    }
    if !explorer_allowed(path)? {
        return Ok(());
    }
    // Explorer is invoked directly (no shell), with the path as a single argument.
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Der Explorer ließ sich nicht öffnen: {e}"))
}

/// Renders the shell icon of any file system item as a PNG data URL.
#[cfg(windows)]
pub fn icon_data_url(path: &Path, size: i32) -> Result<String, String> {
    use base64::Engine;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::DeleteObject;
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};

    let (width, height, rgba) = with_com(true, || {
        // SAFETY: COM is initialized; the HBITMAP returned by GetImage is owned by us and deleted below.
        unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).map_err(|e| e.message().to_string())?;
            let bitmap = factory
                .GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
                .map_err(|e| e.message().to_string())?;
            let pixels = read_bitmap(bitmap);
            let _ = DeleteObject(bitmap.into());
            pixels
        }
    })?;
    let png = encode_png(width, height, &rgba)?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

/// Copies a 32-bit HBITMAP into straight-alpha RGBA bytes.
#[cfg(windows)]
unsafe fn read_bitmap(bitmap: windows::Win32::Graphics::Gdi::HBITMAP) -> Result<(u32, u32, Vec<u8>), String> {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };

    let mut info_bitmap = BITMAP::default();
    let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut info_bitmap as *mut BITMAP as *mut c_void));
    if read == 0 {
        return Err("Das Symbol ließ sich nicht lesen".into());
    }
    let width = info_bitmap.bmWidth;
    let height = info_bitmap.bmHeight.abs();
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let dc = CreateCompatibleDC(None);
    let lines = GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    if lines == 0 {
        return Err("Das Symbol ließ sich nicht kopieren".into());
    }
    bgra_premultiplied_to_rgba(&mut pixels);
    Ok((width as u32, height as u32, pixels))
}

/// Converts premultiplied BGRA to straight RGBA in place. Legacy icons
/// without an alpha channel (all alpha bytes zero) are treated as opaque.
pub fn bgra_premultiplied_to_rgba(pixels: &mut [u8]) {
    let has_alpha = pixels.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    for px in pixels.as_chunks_mut::<4>().0 {
        let (b, g, r) = (px[0] as u32, px[1] as u32, px[2] as u32);
        let a = if has_alpha { px[3] as u32 } else { 255 };
        let unpremultiply = |c: u32| if a == 0 || a == 255 { c } else { ((c * 255 + a / 2) / a).min(255) };
        px[0] = unpremultiply(r) as u8;
        px[1] = unpremultiply(g) as u8;
        px[2] = unpremultiply(b) as u8;
        px[3] = a as u8;
    }
}

pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn open_path(_path: &Path) -> Result<(), String> {
    Err("Öffnen geht nur unter Windows".into())
}

#[cfg(not(windows))]
pub fn reveal_path(_path: &Path) -> Result<(), String> {
    Err("Im Explorer zeigen geht nur unter Windows".into())
}

#[cfg(not(windows))]
pub fn icon_data_url(_path: &Path, _size: i32) -> Result<String, String> {
    Err("Symbole gibt es nur unter Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_shell_gets_its_kind_of_thread_from_lives_threads_too() {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
        std::thread::spawn(|| {
            // SAFETY: each success is balanced with CoUninitialize on the same thread.
            unsafe {
                assert!(CoInitializeEx(None, COINIT_MULTITHREADED).is_ok());
                // On its own thread COM is there already, and of the kind the shell wants.
                let right_kind = in_shell(|| {
                    let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    if hr.is_ok() {
                        CoUninitialize();
                    }
                    Ok(hr.is_ok())
                });
                assert_eq!(right_kind, Ok(true));
                // What isn't there is an error to tell, not a no to Windows' question.
                let error = run_program("nova-gibt-es-nicht.exe", "").unwrap_err();
                assert_ne!(error, DECLINED);
                assert!(error.contains("Fehler 2"), "{error}");
                CoUninitialize();
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn explorer_opens_once_per_place_and_only_so_often() {
        let start = Instant::now();
        let mut recent = Vec::new();
        let place = Path::new(r"C:\Users\me\Downloads");
        // The same request a hundred times in a row: one window.
        assert_eq!(explorer_request(&mut recent, start, place), Explorer::Open);
        for _ in 0..100 {
            assert_eq!(explorer_request(&mut recent, start, place), Explorer::AlreadyOpen);
        }
        // Asked for again later, it opens.
        let later = start + SAME_PLACE + Duration::from_millis(1);
        assert_eq!(explorer_request(&mut recent, later, place), Explorer::Open);
        // Different places, too many at once.
        for i in 2..MOST_WINDOWS {
            assert_eq!(explorer_request(&mut recent, later, Path::new(&format!(r"C:\{i}"))), Explorer::Open);
        }
        assert_eq!(explorer_request(&mut recent, later, Path::new(r"C:\one-more")), Explorer::TooMany);
        // And it recovers.
        assert_eq!(explorer_request(&mut recent, later + WINDOW_SPAN, Path::new(r"C:\one-more")), Explorer::Open);
    }

    #[test]
    fn knows_what_opens_explorer() {
        let dir = std::env::temp_dir();
        assert!(opens_explorer(&dir));
        assert!(opens_explorer(Path::new(r"C:\ProgramData\Start Menu\File Explorer.lnk")));
        assert!(!opens_explorer(Path::new(r"C:\Users\me\notes.txt")));
    }

    #[test]
    fn converts_premultiplied_bgra() {
        // Half-transparent pure red (premultiplied: r = 128) and an opaque blue pixel.
        let mut pixels = vec![0, 0, 128, 128, 255, 0, 0, 255];
        bgra_premultiplied_to_rgba(&mut pixels);
        assert_eq!(&pixels[..4], &[255, 0, 0, 128]);
        assert_eq!(&pixels[4..], &[0, 0, 255, 255]);
    }

    #[test]
    fn legacy_icons_without_alpha_become_opaque() {
        let mut pixels = vec![10, 20, 30, 0, 40, 50, 60, 0];
        bgra_premultiplied_to_rgba(&mut pixels);
        assert_eq!(pixels, vec![30, 20, 10, 255, 60, 50, 40, 255]);
    }

    #[test]
    fn encodes_valid_png() {
        let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[cfg(windows)]
    #[test]
    fn renders_icons_for_system_files() {
        let notepad = std::path::PathBuf::from(std::env::var("WINDIR").unwrap()).join("notepad.exe");
        let url = icon_data_url(&notepad, 48).unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
    }
}
