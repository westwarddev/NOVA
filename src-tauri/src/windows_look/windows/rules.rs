//! Which windows NOVA may dress, decided from a few facts about each, without touching it.
//! When in doubt a window is left alone: a frame in the wrong colour is nothing, a game or a
//! window of Windows itself behaving oddly is.

/// What NOVA looked up about a window that could be a program's (see `hand::facts`).
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// Windows' name for the kind of window.
    pub class: String,
    /// The program's file name without ".exe", lower case ("winword"); empty when unknown.
    pub program: String,
    /// The program's full path, lower case.
    pub path: String,
    /// Covers its whole display, without a frame of its own.
    pub fullscreen: bool,
    /// Runs with more rights than an ordinary program, or won't say.
    pub elevated: bool,
    /// Windows draws its title bar (not the program itself). None while it can't be told: minimized.
    pub title_bar: Option<bool>,
}

/// Why a window stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Windows itself: Start, the taskbar, the task manager, sign-in.
    System,
    Fullscreen,
    Game,
    Elevated,
    /// The user wants this program left alone.
    Exception,
}

/// Explorer's windows that are ordinary ones: folders, and its dialogs (copying, "Ausführen").
const EXPLORER_WINDOWS: &[&str] = &["CabinetWClass", "ExploreWClass", "#32770", "OperationStatusWindow"];

/// Surfaces of Windows, whoever shows them.
const SHELL_CLASSES: &[&str] = &[
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "TaskManagerWindow",
    "#32768",
    "tooltips_class32",
];

/// Programs that are part of Windows and no one's window to dress.
const SYSTEM_PROGRAMS: &[&str] = &[
    "taskmgr",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "shellhost",
    "searchhost",
    "searchapp",
    "textinputhost",
    "lockapp",
    "logonui",
    "consent",
    "credentialuibroker",
    "securityhealthsystray",
    "securityhealthhost",
    "sihost",
    "dwm",
    "csrss",
    "winlogon",
    "gamebar",
    "gamebarftserver",
    "screenclippinghost",
    "magnify",
    "osk",
];

/// Folders game launchers install into.
const GAME_FOLDERS: &[&str] = &[r"\steamapps\common\", r"\xboxgames\", r"\epic games\", r"\riot games\", r"\gog galaxy\games\", r"\gog games\", r"\ea games\", r"\origin games\", r"\ubisoft game launcher\games\", r"\rockstar games\", r"\modifiablewindowsapps\", r"\roblox\versions\"];
/// What lies in such a folder, or is made with a game engine, and is no game.
const NOT_GAMES: &[&str] = &[
    "steam", "steamwebhelper", "epicgameslauncher", "epicwebhelper", "riotclientservices", "riotclientux", "riotclientuxrender", "riot client", "launcher", "robloxstudiobeta", "blender", "wallpaper32", "wallpaper64", "soundpad", "obs64", "aseprite", "krita", "scrcpy",
];
/// The windows game engines make, whatever folder the game lies in.
const GAME_CLASSES: &[&str] = &["UnityWndClass", "UnrealWindow", "GLFW30", "LWJGL", "SDL_app", "SDL_Window", "Valve001", "CryENGINE", "YYGameMakerYY", "SFML_Window", "RiotWindowClass", "WINDOWSCLIENT", "ApplicationGameWindow", "grcWindow", "sgaWindow"];
const GAME_PROGRAMS: &[&str] = &["robloxplayerbeta", "minecraft.windows"];

fn is_game(facts: &Facts) -> bool {
    let program = facts.program.as_str();
    if NOT_GAMES.contains(&program) {
        return false;
    }
    // "-shipping" is Unreal's name for a finished game's program.
    GAME_PROGRAMS.contains(&program) || program.ends_with("-shipping") || GAME_CLASSES.contains(&facts.class.as_str()) || GAME_FOLDERS.iter().any(|folder| facts.path.contains(folder))
}

/// Whether NOVA may dress this window. `except`: the programs the user wants left alone.
pub fn judge(facts: &Facts, except: &[String]) -> Result<(), Why> {
    let explorers_own = facts.program == "explorer" && !EXPLORER_WINDOWS.contains(&facts.class.as_str());
    // A program that doesn't even say its name is one of Windows' protected ones.
    if facts.program.is_empty() || explorers_own || SHELL_CLASSES.contains(&facts.class.as_str()) || SYSTEM_PROGRAMS.contains(&facts.program.as_str()) {
        return Err(Why::System);
    }
    if is_game(facts) {
        return Err(Why::Game);
    }
    if facts.elevated {
        return Err(Why::Elevated);
    }
    if except.iter().any(|program| *program == facts.program) {
        return Err(Why::Exception);
    }
    if facts.fullscreen {
        return Err(Why::Fullscreen);
    }
    Ok(())
}

/// Windows draws the title bar when the content starts clearly further below the window's upper
/// edge than beside its left one: frame and title bar there, only the frame here. Programs that
/// draw their own bar (browsers, Office) start at the top, or just below the frame when maximized.
/// Holds at every scale: a title bar is 23 px at 100 % and only grows from there.
pub fn has_title_bar(above: i32, beside: i32) -> bool {
    above - beside.max(0) >= 15
}

/// A rectangle on the screens: left, top, right, bottom.
pub type Area = (i32, i32, i32, i32);

/// Covers the whole display and isn't just maximized (a maximized window keeps its title bar's
/// style; with a hidden taskbar it covers the display too).
pub fn is_fullscreen(window: Area, display: Area, maximized: bool, captioned: bool) -> bool {
    let covers = window.0 <= display.0 && window.1 <= display.1 && window.2 >= display.2 && window.3 >= display.3;
    covers && !(maximized && captioned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(program: &str, class: &str, path: &str) -> Facts {
        Facts { class: class.into(), program: program.into(), path: path.into(), fullscreen: false, elevated: false, title_bar: Some(true) }
    }

    #[test]
    fn dresses_ordinary_programs() {
        for facts in [
            app("notepad++", "Notepad++", r"c:\program files\notepad++\notepad++.exe"),
            app("chrome", "Chrome_WidgetWin_1", r"c:\program files\google\chrome\application\chrome.exe"),
            app("explorer", "CabinetWClass", r"c:\windows\explorer.exe"),
            app("calculatorapp", "ApplicationFrameWindow", r"c:\program files\windowsapps\microsoft.windowscalculator\calculatorapp.exe"),
            app("steamwebhelper", "SDL_app", r"c:\program files (x86)\steam\bin\cef\cef.win7x64\steamwebhelper.exe"),
            app("epicgameslauncher", "UnrealWindow", r"c:\program files\epic games\launcher\portal\binaries\win64\epicgameslauncher.exe"),
        ] {
            assert_eq!(judge(&facts, &[]), Ok(()), "{}", facts.program);
        }
    }

    #[test]
    fn leaves_windows_itself_alone() {
        for facts in [
            app("explorer", "Shell_TrayWnd", r"c:\windows\explorer.exe"),
            app("explorer", "Progman", r"c:\windows\explorer.exe"),
            app("explorer", "SomethingNew", r"c:\windows\explorer.exe"),
            app("startmenuexperiencehost", "Windows.UI.Core.CoreWindow", r"c:\windows\systemapps\x\startmenuexperiencehost.exe"),
            app("taskmgr", "TaskManagerWindow", r"c:\windows\system32\taskmgr.exe"),
            app("", "Whatever", ""),
        ] {
            assert_eq!(judge(&facts, &[]), Err(Why::System), "{} {}", facts.program, facts.class);
        }
    }

    #[test]
    fn never_touches_games_in_a_window_either() {
        for facts in [
            app("cs2", "SDL_app", r"d:\steamlibrary\steamapps\common\counter-strike global offensive\game\bin\win64\cs2.exe"),
            app("motion soccer pro", "Window", r"e:\steamlibrary\steamapps\common\motion soccer\motion soccer pro.exe"),
            app("forza", "ApplicationFrameWindow", r"c:\xboxgames\forza\content\forza.exe"),
            app("fortniteclient-win64-shipping", "UnrealWindow", r"c:\games\fortnite\fortniteclient-win64-shipping.exe"),
            app("mygame", "UnityWndClass", r"c:\users\me\desktop\mygame\mygame.exe"),
            app("javaw", "GLFW30", r"c:\users\me\appdata\roaming\modrinthapp\java\bin\javaw.exe"),
            app("robloxplayerbeta", "WINDOWSCLIENT", r"c:\users\me\appdata\local\roblox\versions\version-1\robloxplayerbeta.exe"),
        ] {
            assert_eq!(judge(&facts, &[]), Err(Why::Game), "{}", facts.program);
        }
    }

    #[test]
    fn leaves_fullscreen_elevated_and_excepted_windows_alone() {
        let plain = app("vlc", "Qt5QWindowIcon", r"c:\program files\videolan\vlc\vlc.exe");
        assert_eq!(judge(&Facts { fullscreen: true, ..plain.clone() }, &[]), Err(Why::Fullscreen));
        assert_eq!(judge(&Facts { elevated: true, ..plain.clone() }, &[]), Err(Why::Elevated));
        assert_eq!(judge(&plain, &["vlc".into()]), Err(Why::Exception));
        assert_eq!(judge(&plain, &["vl".into()]), Ok(()));
    }

    #[test]
    fn tells_windows_title_bars_from_drawn_ones() {
        // 100 %: 23 px title bar and 8 px frame; a small dialog has a thinner frame.
        assert!(has_title_bar(31, 8) && has_title_bar(26, 3));
        // A browser: its content starts at the top, or below the frame when maximized.
        assert!(!has_title_bar(0, 8) && !has_title_bar(1, 8) && !has_title_bar(8, 8));
        // 300 %.
        assert!(has_title_bar(93, 24) && !has_title_bar(24, 24));
    }

    #[test]
    fn a_maximized_window_is_not_fullscreen() {
        let display = (0, 0, 1920, 1080);
        // With NOVA's dock the taskbar is hidden, so a maximized window covers the display too.
        assert!(!is_fullscreen((-8, -8, 1928, 1088), display, true, true));
        assert!(is_fullscreen((0, 0, 1920, 1080), display, false, false));
        assert!(is_fullscreen((0, 0, 1920, 1080), display, true, false));
        assert!(!is_fullscreen((0, 0, 1920, 1040), display, false, false));
        assert!(is_fullscreen((1920, 0, 4480, 1440), (1920, 0, 4480, 1440), false, false));
    }
}
