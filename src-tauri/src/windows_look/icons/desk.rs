//! The desktop as it lies there right now: which icons Explorer shows, how large and where.
//! Only asked, never changed; the page's preview is a piece of exactly this picture.

#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    /// What Windows calls the thing: a file's path, or "::{…}" for the Recycle Bin and its kind.
    pub target: String,
    /// What stands under it.
    pub name: String,
    /// The upper left corner of the icon, in pixels of its screen.
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Desk {
    /// The screen most of the icons lie on, in pixels.
    pub width: i32,
    pub height: i32,
    /// How large one icon is, in pixels of the screen.
    pub icon: i32,
    /// Windows' zoom on that screen; 1 for 100 %.
    pub scale: f64,
    /// Only the icons on that screen.
    pub spots: Vec<Spot>,
}

/// None when Explorer isn't there to ask (or its desktop icons are switched off).
#[cfg(windows)]
pub fn look() -> Option<Desk> {
    crate::shell::with_com(true, || unsafe { ask() }.map_err(|e| e.message())).ok().flatten()
}

#[cfg(windows)]
unsafe fn ask() -> windows::core::Result<Option<Desk>> {
    use windows::core::Interface;
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, EnumDisplayMonitors, GetDC, GetDeviceCaps, ReleaseDC, HDC, HMONITOR, LOGPIXELSX};
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_LOCAL_SERVER};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{Common::ITEMIDLIST, IFolderView2, IShellBrowser, IShellItem, IShellWindows, SID_STopLevelBrowser, ShellWindows, FOLDERVIEWMODE, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, SVGIO_ALLVIEW, SWC_DESKTOP, SWFO_NEEDDISPATCH};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible};

    unsafe extern "system" fn collect(_: HMONITOR, _: HDC, place: *mut RECT, list: windows::Win32::Foundation::LPARAM) -> windows::core::BOOL {
        // SAFETY: `list` is the Vec below, alive for the whole call.
        unsafe { (*(list.0 as *mut Vec<RECT>)).push(*place) };
        true.into()
    }

    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let mut handle = 0i32;
    // 0 is the desktop itself (CSIDL_DESKTOP).
    let desktop = windows.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut handle, SWFO_NEEDDISPATCH)?;
    let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
    let view = browser.QueryActiveShellView()?;
    let window = view.GetWindow()?;
    let list = FindWindowExW(Some(window), None, windows::core::w!("SysListView32"), None).unwrap_or(HWND(window.0));
    if !IsWindowVisible(list).as_bool() {
        return Ok(None);
    }
    let folder: IFolderView2 = view.cast()?;
    let (mut mode, mut icon) = (FOLDERVIEWMODE(0), 0i32);
    folder.GetViewModeAndIconSize(&mut mode, &mut icon)?;
    // Explorer counts from the upper left corner of all screens together.
    let mut origin = POINT::default();
    let _ = ClientToScreen(list, &mut origin);

    let mut found: Vec<Spot> = Vec::new();
    for index in 0..folder.ItemCount(SVGIO_ALLVIEW)? {
        let item: *mut ITEMIDLIST = folder.Item(index)?;
        let position = folder.GetItemPosition(item);
        CoTaskMemFree(Some(item.cast()));
        let Ok(at) = position else { continue };
        let Ok(item) = folder.GetItem::<IShellItem>(index) else { continue };
        let called = |how| {
            let name = item.GetDisplayName(how).ok()?;
            let text = name.to_string().ok();
            CoTaskMemFree(Some(name.0.cast()));
            text
        };
        let Some(target) = called(SIGDN_DESKTOPABSOLUTEPARSING) else { continue };
        found.push(Spot { target, name: called(SIGDN_NORMALDISPLAY).unwrap_or_default(), x: origin.x + at.x, y: origin.y + at.y });
    }
    let mut screens: Vec<RECT> = Vec::new();
    let _ = EnumDisplayMonitors(None, None, Some(collect), windows::Win32::Foundation::LPARAM((&raw mut screens) as isize));
    let on = |screen: &RECT, x: i32, y: i32| (screen.left..screen.right).contains(&x) && (screen.top..screen.bottom).contains(&y);
    let Some(screen) = screens.iter().max_by_key(|screen| (found.iter().filter(|spot| on(screen, spot.x, spot.y)).count(), screen.left == 0 && screen.top == 0)) else { return Ok(None) };
    let spots = found.into_iter().filter(|spot| on(screen, spot.x, spot.y)).map(|spot| Spot { x: spot.x - screen.left, y: spot.y - screen.top, ..spot }).collect();
    let paper = GetDC(None);
    let dpi = GetDeviceCaps(Some(paper), LOGPIXELSX);
    ReleaseDC(None, paper);
    Ok(Some(Desk { width: screen.right - screen.left, height: screen.bottom - screen.top, icon, scale: f64::from(dpi.max(96)) / 96.0, spots }))
}

#[cfg(not(windows))]
pub fn look() -> Option<Desk> {
    None
}
