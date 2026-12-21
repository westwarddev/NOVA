//! NOVA's hand on other programs' windows, from outside: Windows lets any program set how the
//! window manager draws a window (DwmSetWindowAttribute). Nothing is put into another program,
//! no message is sent to it, so one that hangs can't hold NOVA up.
//!
//! What can be asked back was looked up on build 26200: the corners and the dark title bar can,
//! the colours can't. So the original of the first two is kept, and colours go back to
//! "as Windows does it" (a program that had set one of its own sets it again when it is next
//! in front, or when it starts anew).
//!
//! Where the original is kept: on the window itself, as a property (SetProp, as FancyZones does
//! it). It is there as long as the window is, also after a crash of NOVA, and goes with it.

use windows::core::{w, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED, DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Security::{GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY};
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW, GetPropW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, RemovePropW, SetPropW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, WS_CAPTION, WS_CHILD,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_THICKFRAME,
};

use super::rules::{self, Facts};
use super::wear::{number, Line, Wear};

/// The property's name on a window NOVA dresses.
const NOTE: PCWSTR = w!("NOVA.WindowLook");
/// A token from here up belongs to a program with administrator rights (SECURITY_MANDATORY_HIGH_RID).
const HIGH: u32 = 0x3000;

fn handle(window: isize) -> HWND {
    HWND(window as *mut core::ffi::c_void)
}

fn set(window: HWND, what: DWMWINDOWATTRIBUTE, value: u32) -> bool {
    // SAFETY: a 4-byte value and its size; a window that has gone away just fails.
    unsafe { DwmSetWindowAttribute(window, what, (&raw const value).cast(), size_of::<u32>() as u32) }.is_ok()
}

fn get(window: HWND, what: DWMWINDOWATTRIBUTE) -> Option<u32> {
    let mut value = 0u32;
    // SAFETY: room for a 4-byte value and its size; a window that has gone away just fails.
    unsafe { DwmGetWindowAttribute(window, what, (&raw mut value).cast(), size_of::<u32>() as u32) }.ok().map(|()| value)
}

/// What NOVA changed about a window, small enough to lie on the window as one number.
/// For what can be asked back: (how it was, what NOVA set).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Note {
    border: bool,
    title: bool,
    corners: Option<(u32, u32)>,
    dark: Option<(u32, u32)>,
}

impl Note {
    fn pack(self) -> usize {
        let pair = |pair: Option<(u32, u32)>| pair.map_or(0, |(was, set)| 1 | (was as usize & 3) << 1 | (set as usize & 3) << 3);
        // The first bit says "a note": a property can't be 0.
        1 | usize::from(self.border) << 1 | usize::from(self.title) << 2 | pair(self.corners) << 3 | pair(self.dark) << 8
    }

    fn unpack(raw: usize) -> Note {
        let pair = |bits: usize| (bits & 1 != 0).then_some(((bits >> 1 & 3) as u32, (bits >> 3 & 3) as u32));
        Note { border: raw & 2 != 0, title: raw & 4 != 0, corners: pair(raw >> 3), dark: pair(raw >> 8) }
    }

    fn of(window: HWND) -> Option<Note> {
        // SAFETY: reads a property by a fixed name; none or a dead window gives null.
        let raw = unsafe { GetPropW(window, NOTE) }.0 as usize;
        (raw & 1 != 0).then(|| Note::unpack(raw))
    }

    fn keep(self, window: HWND) -> bool {
        // SAFETY: writes a plain number under NOVA's own name; nobody dereferences it.
        unsafe {
            if self == Note::default() {
                let _ = RemovePropW(window, NOTE);
                true
            } else {
                SetPropW(window, NOTE, Some(HANDLE(self.pack() as *mut core::ffi::c_void))).is_ok()
            }
        }
    }
}

/// NOVA has changed something about this window.
pub fn wears(window: isize) -> bool {
    Note::of(handle(window)).is_some()
}

/// The window's title bar has NOVA's colours.
pub fn wears_title(window: isize) -> bool {
    Note::of(handle(window)).is_some_and(|note| note.title)
}

/// For something that can be asked back: the note to leave on the window, and what to set, if
/// anything. `noted`: from the last time; `wanted`: None puts it as it was.
fn plan(now: u32, noted: Option<(u32, u32)>, wanted: Option<u32>) -> (Option<(u32, u32)>, Option<u32>) {
    // What the program set itself since NOVA did counts as how it wants it.
    let was = noted.filter(|(_, set)| *set == now).map_or(now, |(was, _)| was);
    let target = wanted.unwrap_or(was);
    ((target != was).then_some((was, target)), (target != now).then_some(target))
}

/// Gives the window this look; what the look leaves to Windows goes back to how it was.
pub fn put_on(window: isize, wear: &Wear) {
    let window = handle(window);
    let noted = Note::of(window);
    if noted.is_none() && *wear == Wear::default() {
        return;
    }
    let before = noted.unwrap_or_default();
    let asked = |what, noted, wanted| get(window, what).map_or((noted, None), |now| plan(now, noted, wanted));
    let (corners, set_corners) = asked(DWMWA_WINDOW_CORNER_PREFERENCE, before.corners, wear.corners);
    // Dark or light title bar: the buttons in it are white or black by this.
    let (dark, set_dark) = asked(DWMWA_USE_IMMERSIVE_DARK_MODE, before.dark, wear.title.map(|title| u32::from(title.dark)));
    // Written down before anything changes, and kept until it is back: a crash in between still finds it.
    let ahead = Note { border: before.border || wear.border.is_some(), title: before.title || wear.title.is_some(), corners: corners.or(before.corners), dark: dark.or(before.dark) };
    if ahead != before && !ahead.keep(window) {
        // Windows doesn't let NOVA near this window.
        return;
    }
    let border = match wear.border {
        Some(Line::Color(color)) => set(window, DWMWA_BORDER_COLOR, number(color)) || before.border,
        Some(Line::Hidden) => set(window, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE) || before.border,
        None => before.border && !set(window, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT),
    };
    let title = match wear.title {
        Some(title) => {
            set(window, DWMWA_TEXT_COLOR, number(title.text));
            set(window, DWMWA_CAPTION_COLOR, number(title.back)) || before.title
        }
        None if before.title => {
            set(window, DWMWA_TEXT_COLOR, DWMWA_COLOR_DEFAULT);
            !set(window, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT)
        }
        None => false,
    };
    for (what, value) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, set_dark), (DWMWA_WINDOW_CORNER_PREFERENCE, set_corners)] {
        if let Some(value) = value {
            set(window, what, value);
        }
    }
    let note = Note { border, title, corners, dark };
    if note != ahead {
        note.keep(window);
    }
}

/// Everything about this window as it was.
pub fn take_off(window: isize) {
    if wears(window) {
        put_on(window, &Wear::default());
    }
}

/// Every top-level window there is, hidden ones too.
pub fn all() -> Vec<isize> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: the Vec handed to EnumWindows below, which waits for this.
        unsafe { (*(list.0 as *mut Vec<isize>)).push(window.0 as isize) };
        true.into()
    }
    let mut windows: Vec<isize> = Vec::with_capacity(256);
    // SAFETY: the callback only pushes into `windows`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
    windows
}

/// Gives every window that wears NOVA's look its own back, also ones NOVA can't see right now
/// (on another desktop, hidden). How many there were.
pub fn take_all_off() -> usize {
    all().into_iter().filter(|window| wears(*window)).map(take_off).count()
}

/// The window a control or a part belongs to.
pub fn root(window: isize) -> isize {
    // SAFETY: a plain query; a window that has gone away gives null.
    unsafe { GetAncestor(handle(window), GA_ROOT) }.0 as isize
}

fn area(rect: RECT) -> rules::Area {
    (rect.left, rect.top, rect.right, rect.bottom)
}

/// Where the window is, and whether it fills its display.
pub fn place(window: isize) -> Option<(rules::Area, bool)> {
    let window = handle(window);
    let mut rect = RECT::default();
    let mut display = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: plain queries with valid out pointers.
    unsafe {
        GetWindowRect(window, &mut rect).ok()?;
        let known = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut display).as_bool();
        let captioned = GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        let fullscreen = known && !IsIconic(window).as_bool() && rules::is_fullscreen(area(rect), area(display.rcMonitor), IsZoomed(window).as_bool(), captioned);
        Some((area(rect), fullscreen))
    }
}

/// Windows draws this window's title bar, as far as its measures tell; None while it is minimized.
fn title_bar(window: HWND) -> Option<bool> {
    // SAFETY: plain queries with valid out pointers.
    unsafe {
        if IsIconic(window).as_bool() {
            return None;
        }
        if GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0 {
            return Some(false);
        }
        let (mut rect, mut content) = (RECT::default(), POINT::default());
        if GetWindowRect(window, &mut rect).is_err() || !ClientToScreen(window, &mut content).as_bool() {
            return Some(false);
        }
        Some(rules::has_title_bar(content.y - rect.top, content.x - rect.left))
    }
}

/// Windows shows it somewhere: not hidden, not asleep (a Store app in the background), not on
/// another virtual desktop. Such a one is dressed when it appears.
fn on_screen(window: HWND) -> bool {
    // SAFETY: a plain query.
    unsafe { IsWindowVisible(window) }.as_bool() && get(window, DWMWA_CLOAKED).unwrap_or(0) == 0
}

/// A window of a program, with a frame: no control, menu, tooltip, overlay or tool palette.
fn framed(window: HWND) -> bool {
    // SAFETY: plain queries.
    let (style, more) = unsafe { (GetWindowLongPtrW(window, GWL_STYLE) as u32, GetWindowLongPtrW(window, GWL_EXSTYLE) as u32) };
    let frame = style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_THICKFRAME.0 != 0;
    style & WS_CHILD.0 == 0 && frame && more & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) == 0
}

fn class_of(window: HWND) -> String {
    let mut class = [0u16; 128];
    // SAFETY: the buffer is passed with its length.
    let len = unsafe { GetClassNameW(window, &mut class) };
    String::from_utf16_lossy(&class[..len.max(0) as usize])
}

/// A Store app's window belongs to Windows' frame host; the app itself owns a window inside it.
fn process_inside(window: HWND, host: u32) -> u32 {
    unsafe extern "system" fn other(child: HWND, found: LPARAM) -> BOOL {
        // SAFETY: the pair handed to EnumChildWindows below, which waits for this.
        let (host, app) = unsafe { &mut *(found.0 as *mut (u32, u32)) };
        let mut pid = 0u32;
        // SAFETY: a plain query.
        unsafe { GetWindowThreadProcessId(child, Some(&mut pid)) };
        if pid != 0 && pid != *host {
            *app = pid;
        }
        (*app == *host).into()
    }
    let mut found = (host, host);
    // SAFETY: the callback only writes into `found`, which outlives the call.
    let _ = unsafe { EnumChildWindows(Some(window), Some(other), LPARAM(&raw mut found as isize)) };
    found.1
}

/// A program's path and whether it has more rights than an ordinary one. One that won't say
/// counts as having them.
fn program(pid: u32) -> (String, bool) {
    // SAFETY: handles are closed right away; every buffer is passed with its size.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (String::new(), true) };
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let path = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len).map(|()| String::from_utf16_lossy(&buffer[..len as usize])).unwrap_or_default();
        let mut token = HANDLE::default();
        let mut level = None;
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_ok() {
            // A label and the SID it points to; 8-byte aligned as the label needs it.
            let mut label = [0u64; 16];
            let mut size = 0u32;
            if GetTokenInformation(token, TokenIntegrityLevel, Some(label.as_mut_ptr().cast()), size_of_val(&label) as u32, &mut size).is_ok() {
                let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
                let last = u32::from(*GetSidSubAuthorityCount(sid)).saturating_sub(1);
                level = Some(*GetSidSubAuthority(sid, last));
            }
            let _ = CloseHandle(token);
        }
        let _ = CloseHandle(process);
        (path, level.is_none_or(|level| level >= HIGH))
    }
}

/// "winword" from "C:\…\WINWORD.EXE".
fn stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    file.strip_suffix(".exe").map(str::to_string).unwrap_or(file)
}

/// A program's window on the screen and who it belongs to; None for anything that isn't one, and
/// for NOVA's own. The quick questions come first: most windows end there.
pub fn facts(window: isize) -> Option<(Facts, String)> {
    let id = window;
    let window = handle(window);
    if !framed(window) || !on_screen(window) {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: a plain query.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let class = class_of(window);
    let (mut path, mut elevated) = program(pid);
    if class == "ApplicationFrameWindow" {
        let app = process_inside(window, pid);
        if app != pid {
            let inside = program(app);
            path = inside.0;
            elevated |= inside.1;
        }
    }
    let facts = Facts { class, program: stem(&path), path: path.to_lowercase(), fullscreen: place(id).is_some_and(|(_, fullscreen)| fullscreen), elevated, title_bar: title_bar(window) };
    Some((facts, path))
}

/// What a program calls itself ("Visual Studio Code"), from its file. Needs COM on this thread.
pub fn describe(path: &str) -> Option<String> {
    use windows::core::GUID;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
    const FILE_DESCRIPTION: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x0cef7d53_fa64_11d1_a203_0000f81fedee), pid: 3 };
    // SAFETY: COM is initialized by the caller; the returned string is freed.
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let text = item.GetString(&FILE_DESCRIPTION).ok()?;
        let name = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const core::ffi::c_void));
        let name: String = name.trim().chars().take(60).collect();
        (!name.is_empty()).then_some(name)
    }
}
