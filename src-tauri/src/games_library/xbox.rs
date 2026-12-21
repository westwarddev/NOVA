//! Games from the Xbox app and the Microsoft Store (Game Pass ones too), read only. Windows
//! notes every package registered for this user in its AppModel repository (registry, current
//! user), with the folder it lies in. Of those only games count: a `MicrosoftGame.config` in
//! the package's folder (games made with Microsoft's game kit, as the Xbox app installs them)
//! or a folder inside an `XboxGames` folder. Not every Store app.
//!
//! Name, start id and logo come from the package's own manifests; its largest square logo
//! becomes the cover (a file in the package, nothing from the internet). Started like the Start
//! menu does, through `shell:AppsFolder\<AUMID>`, with an id checked character by character.

use std::path::{Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::Reader;

use super::{clean_name, folder, inside, xml_unescape, Found, Launch, LONGEST_MANIFEST};

/// Files looked at in a logo's folder (a package keeps a few dozen scaled copies of each).
const MOST_LOGO_FILES: usize = 800;

/// `Microsoft.624F8B84B80_3.441.1.0_x64__8wekyb3d8bbwe` → `Microsoft.624F8B84B80_8wekyb3d8bbwe`:
/// a package's full name (name, version, architecture, resource id, publisher id) to its family.
pub fn family_of(full_name: &str) -> Option<String> {
    let parts: Vec<&str> = full_name.split('_').collect();
    let [name, _version, _arch, _resource, publisher] = parts.as_slice() else { return None };
    let family = format!("{name}_{publisher}");
    valid_family(&family).then_some(family)
}

/// A package family: its name (3 to 50 of `A-Z a-z 0-9 . -`) and the 13 letters of its publisher.
pub fn valid_family(family: &str) -> bool {
    let Some((name, publisher)) = family.split_once('_') else { return false };
    (3..=50).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && publisher.len() == 13
        && publisher.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
}

/// An app's id in its package: letters, digits and dots, starting with a letter, at most 64.
fn valid_app_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.starts_with(|c: char| c.is_ascii_alphabetic()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') && !id.contains("..") && !id.ends_with('.')
}

/// `<family>!<app>`, exactly as `valid_family` and `valid_app_id` allow: nothing else reaches
/// `shell:AppsFolder\`.
pub fn aumid_allowed(aumid: &str) -> bool {
    aumid.split_once('!').is_some_and(|(family, app)| valid_family(family) && valid_app_id(app))
}

/// A name as written, not a reference to the package's resources (`ms-resource:…`, `@{…}`).
pub fn literal(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && !text.to_lowercase().starts_with("ms-resource:") && !text.starts_with("@{")).then(|| text.to_string())
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppxManifest {
    /// The package's own name (`Identity Name`).
    pub name: String,
    pub display_name: Option<String>,
    /// The app that starts the game: the first one listed in Start (not `AppListEntry="none"`).
    pub app_id: Option<String>,
    /// Square logos (relative to the package folder), largest kinds first.
    pub logos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameConfig {
    pub display_name: Option<String>,
    pub logos: Vec<String>,
}

fn attribute(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.local_name().as_ref().eq_ignore_ascii_case(key)).map(|a| xml_unescape(&a.value))
}

#[derive(Default)]
struct App {
    id: String,
    hidden: bool,
    display_name: Option<String>,
    logos: Vec<String>,
}

/// A package's `AppxManifest.xml`: its name, display name, the app to start and its logos.
pub fn parse_appx_manifest(xml: &str) -> Option<AppxManifest> {
    let mut reader = Reader::from_str(xml);
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut manifest = AppxManifest::default();
    let mut store_logo: Option<String> = None;
    let mut apps: Vec<App> = Vec::new();
    loop {
        let (element, empty) = match reader.read_event() {
            Ok(Event::Start(e)) => (e, false),
            Ok(Event::Empty(e)) => (e, true),
            Ok(Event::Text(t)) => {
                text.push_str(&t.xml10_content());
                continue;
            }
            Ok(Event::GeneralRef(r)) => {
                text.push('&');
                text.push_str(&r.into_inner());
                text.push(';');
                continue;
            }
            Ok(Event::End(_)) => {
                let name = path.pop().unwrap_or_default();
                let parent = path.last().map(String::as_str);
                if parent == Some("properties") {
                    let value = xml_unescape(text.trim());
                    match name.as_str() {
                        "displayname" => manifest.display_name = literal(&value),
                        "logo" => store_logo = Some(value).filter(|v| !v.is_empty()),
                        _ => {}
                    }
                }
                text.clear();
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        let name = element.local_name().as_ref().to_ascii_lowercase();
        match name.as_str() {
            "identity" if path.last().map(String::as_str) == Some("package") => manifest.name = attribute(&element, "Name").unwrap_or_default(),
            "application" => apps.push(App { id: attribute(&element, "Id").unwrap_or_default(), ..App::default() }),
            "visualelements" => {
                if let Some(app) = apps.last_mut() {
                    app.hidden = attribute(&element, "AppListEntry").is_some_and(|v| v.eq_ignore_ascii_case("none"));
                    app.display_name = attribute(&element, "DisplayName").and_then(|v| literal(&v));
                    app.logos.extend(["Square150x150Logo", "Square44x44Logo"].iter().filter_map(|key| attribute(&element, key)));
                }
            }
            "defaulttile" => {
                if let Some(app) = apps.last_mut() {
                    // The largest tile first: `best_logo` still measures them all.
                    if let Some(large) = attribute(&element, "Square310x310Logo") {
                        app.logos.insert(0, large);
                    }
                }
            }
            _ => {}
        }
        if !empty {
            text.clear();
            path.push(name);
        }
    }
    if manifest.name.is_empty() {
        return None;
    }
    let chosen = apps.iter().filter(|app| valid_app_id(&app.id)).find(|app| !app.hidden).or_else(|| apps.iter().find(|app| valid_app_id(&app.id)));
    if let Some(app) = chosen {
        manifest.app_id = Some(app.id.clone());
        manifest.logos.extend(app.logos.iter().cloned());
        if manifest.display_name.is_none() {
            manifest.display_name = app.display_name.clone();
        }
    }
    manifest.logos.extend(store_logo);
    Some(manifest)
}

/// A game's `MicrosoftGame.config`: the name and logos its `ShellVisuals` give.
pub fn parse_game_config(xml: &str) -> Option<GameConfig> {
    let mut reader = Reader::from_str(xml);
    let mut is_game = false;
    let mut config = GameConfig::default();
    loop {
        let element = match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => e,
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        match element.local_name().as_ref().to_ascii_lowercase().as_str() {
            "game" => is_game = true,
            "shellvisuals" if is_game => {
                config.display_name = attribute(&element, "DefaultDisplayName").and_then(|v| literal(&v));
                config.logos = ["Square480x480Logo", "Square150x150Logo", "StoreLogo", "Square44x44Logo"].iter().filter_map(|key| attribute(&element, key)).filter(|v| !v.trim().is_empty()).collect();
            }
            _ => {}
        }
    }
    is_game.then_some(config)
}

/// A PNG's width and height, from its first 24 bytes.
pub fn png_size(head: &[u8]) -> Option<(u32, u32)> {
    if head.len() < 24 || &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return None;
    }
    let number = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    Some((number(16), number(20)))
}

/// A file (lower case) is one of the scaled copies Windows picks from for a logo (`stem` and
/// `extension` lower case): `logo.png`, `logo.scale-200.png`, `logo.targetsize-256_altform-unplated.png`.
/// Not the high-contrast ones.
pub fn logo_variant(file: &str, stem: &str, extension: &str) -> bool {
    let Some(middle) = file.strip_prefix(stem).and_then(|rest| rest.strip_suffix(&format!(".{extension}"))) else { return false };
    (middle.is_empty() || middle.starts_with('.')) && !middle.contains("contrast-")
}

/// The largest square picture among the logos the manifests name (each with its scaled copies).
pub fn best_logo(root: &Path, logos: &[String]) -> Option<PathBuf> {
    let mut best: Option<(u32, PathBuf)> = None;
    for logo in logos {
        let Some(path) = inside(root, logo) else { continue };
        let (Some(dir), Some(stem), Some(extension)) = (path.parent(), path.file_stem(), path.extension()) else { continue };
        let (stem, extension) = (stem.to_string_lossy().to_lowercase(), extension.to_string_lossy().to_lowercase());
        if extension != "png" {
            continue;
        }
        let Ok(files) = std::fs::read_dir(dir) else { continue };
        for file in files.flatten().take(MOST_LOGO_FILES) {
            let name = file.file_name().to_string_lossy().to_lowercase();
            if !logo_variant(&name, &stem, &extension) || !file.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let mut head = [0u8; 24];
            let read = std::fs::File::open(file.path()).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head));
            let Some((width, height)) = read.ok().and_then(|_| png_size(&head)) else { continue };
            // Square (a little either way), and not one of the tiny list icons.
            if width < 64 || width.abs_diff(height) * 10 > width {
                continue;
            }
            if best.as_ref().is_none_or(|(size, _)| width > *size) {
                best = Some((width, file.path()));
            }
        }
    }
    best.map(|(_, path)| path)
}

/// The folder lies in an `XboxGames` folder (where the Xbox app installs games).
pub fn in_xbox_folder(root: &Path) -> bool {
    root.components().any(|part| part.as_os_str().eq_ignore_ascii_case("XboxGames"))
}

/// A manifest's text: UTF-8 (with or without its mark) or UTF-16 with its mark.
pub(super) fn read_manifest(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > LONGEST_MANIFEST {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if let Some(wide) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = wide.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    Some(String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned())
}

/// A name Windows keeps as a reference (`@{Package?ms-resource://…}`), in the user's language.
#[cfg(windows)]
fn resolve(text: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::SHLoadIndirectString;
    crate::shell::with_com(true, || {
        let mut buffer = [0u16; 512];
        // SAFETY: the output buffer goes in as a slice with its length; the source is a valid wide string.
        unsafe { SHLoadIndirectString(&HSTRING::from(text), &mut buffer, None) }.map_err(|e| e.message().to_string())?;
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Ok(String::from_utf16_lossy(&buffer[..len]))
    })
    .ok()
}

#[cfg(not(windows))]
fn resolve(_text: &str) -> Option<String> {
    None
}

/// One registered package as a game, when it is one.
fn game_of(full_name: &str, root: &str, display: &str) -> Option<Found> {
    let family = family_of(full_name)?;
    let root = folder(root)?;
    let config = read_manifest(&root.join("MicrosoftGame.config")).and_then(|text| parse_game_config(&text));
    if config.is_none() && !in_xbox_folder(&root) {
        return None;
    }
    let manifest = read_manifest(&root.join("AppxManifest.xml")).and_then(|text| parse_appx_manifest(&text))?;
    let aumid = format!("{family}!{}", manifest.app_id.as_deref()?);
    if !aumid_allowed(&aumid) {
        return None;
    }
    // Windows' own name first (in the user's language), then what the files write.
    let registered = literal(display).or_else(|| display.trim().starts_with("@{").then(|| resolve(display.trim())).flatten().and_then(|name| literal(&name)));
    let name = [registered, config.as_ref().and_then(|c| c.display_name.clone()), manifest.display_name.clone()].into_iter().flatten().map(|name| clean_name(&name)).find(|name| !name.is_empty())?;
    let logos: Vec<String> = config.map(|c| c.logos).unwrap_or_default().into_iter().chain(manifest.logos).collect();
    let logo = best_logo(&root, &logos);
    Some(Found { id: format!("xbox:{family}"), name, source: "xbox", launch: Launch::App(aumid), last_played: None, playtime: None, ready: true, steam_art: None, icon_from: None, roots: vec![root], logo })
}

/// The Xbox and Store games installed for this user.
pub fn games() -> Vec<Found> {
    let mut games: Vec<Found> = Vec::new();
    for (full_name, root, display) in super::registry::packages() {
        if let Some(game) = game_of(&full_name, &root, &display) {
            if !games.iter().any(|g| g.id == game.id) {
                games.push(game);
            }
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10" IgnorableNamespaces="uap">
  <Identity Name="Microsoft.624F8B84B80" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="3.441.1.0" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>Forza Horizon 5 &amp; Friends</DisplayName>
    <PublisherDisplayName>Xbox Game Studios</PublisherDisplayName>
    <Logo>StoreLogo.png</Logo>
  </Properties>
  <Applications>
    <Application Id="Helper" Executable="helper.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="Helper" Square150x150Logo="Helper.png" Square44x44Logo="Helper44.png" Description="x" BackgroundColor="#000000" AppListEntry="none" />
    </Application>
    <Application Id="Game" Executable="ForzaHorizon5.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="ms-resource:AppDisplayName" Square150x150Logo="Assets\Logo.png" Square44x44Logo="Assets\SmallLogo.png" Description="x" BackgroundColor="#000000">
        <uap:DefaultTile Wide310x150Logo="Assets\Wide.png" Square310x310Logo="Assets\Large.png" />
        <uap:SplashScreen Image="SplashScreen.png" />
      </uap:VisualElements>
    </Application>
  </Applications>
</Package>"##;

    #[test]
    fn package_names_become_families_and_start_ids() {
        assert_eq!(family_of("Microsoft.624F8B84B80_3.441.1.0_x64__8wekyb3d8bbwe").as_deref(), Some("Microsoft.624F8B84B80_8wekyb3d8bbwe"));
        assert_eq!(family_of("1527c705-839a-4832-9118-54d4Bd6a0c89_10.0.19640.1000_neutral_neutral_cw5n1h2txyewy").as_deref(), Some("1527c705-839a-4832-9118-54d4Bd6a0c89_cw5n1h2txyewy"));
        assert_eq!(family_of("Microsoft.624F8B84B80_8wekyb3d8bbwe"), None, "a family is no full name");
        assert_eq!(family_of("Bad Name_1.0_x64__8wekyb3d8bbwe"), None);
        assert_eq!(family_of("Game_1.0_x64__8WEKYB3D8BBWE"), None);
        assert!(aumid_allowed("Microsoft.624F8B84B80_8wekyb3d8bbwe!Game"));
        assert!(aumid_allowed("BethesdaSoftworks.Starfield_3275kfvn8vcwc!Game.App2"));
        for bad in ["Microsoft.624F8B84B80_8wekyb3d8bbwe", "x_8wekyb3d8bbwe!Game", "Good.Name_8wekyb3d8bbwe!1Game", "Good.Name_8wekyb3d8bbwe!Ga me", "Good.Name_8wekyb3d8bbwe!Game\\..\\x", "Good.Name_8wekyb3d8bbwe!Game&calc", "Good.Name_8wekyb3d8bbwe!Game.", "..\\x_8wekyb3d8bbwe!Game", "Good.Name_8wekyb3d8bbw!Game"] {
            assert!(!aumid_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn reads_the_app_manifest() {
        let manifest = parse_appx_manifest(MANIFEST).unwrap();
        assert_eq!(manifest.name, "Microsoft.624F8B84B80");
        assert_eq!(manifest.display_name.as_deref(), Some("Forza Horizon 5 & Friends"));
        assert_eq!(manifest.app_id.as_deref(), Some("Game"), "not the hidden helper");
        assert_eq!(manifest.logos, vec!["Assets\\Large.png", "Assets\\Logo.png", "Assets\\SmallLogo.png", "StoreLogo.png"]);
        // Names kept as resources aren't names; the app's own name stands in when it is one.
        let resource = MANIFEST.replace("Forza Horizon 5 &amp; Friends", "ms-resource:DisplayName").replace("ms-resource:AppDisplayName", "Forza Horizon 5");
        assert_eq!(parse_appx_manifest(&resource).unwrap().display_name.as_deref(), Some("Forza Horizon 5"));
        // Only hidden apps: the first still starts.
        let hidden = MANIFEST.replace("BackgroundColor=\"#000000\">", "BackgroundColor=\"#000000\" AppListEntry=\"none\">");
        assert_eq!(parse_appx_manifest(&hidden).unwrap().app_id.as_deref(), Some("Helper"));
        assert!(parse_appx_manifest("<Package><Properties/></Package>").is_none());
        assert!(parse_appx_manifest("kaputt <<<").is_none());
    }

    #[test]
    fn reads_the_game_config() {
        let config = r##"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="Microsoft.624F8B84B80" Publisher="CN=Microsoft Corporation" Version="3.441.1.0"/>
  <ExecutableList><Executable Name="ForzaHorizon5.exe" Id="Game" TargetDeviceFamily="PC"/></ExecutableList>
  <ShellVisuals DefaultDisplayName="Forza Horizon 5" PublisherDisplayName="Xbox Game Studios" StoreLogo="StoreLogo.png" Square150x150Logo="Logo.png" Square44x44Logo="SmallLogo.png" Square480x480Logo="Logo480.png" SplashScreenImage="SplashScreen.png" BackgroundColor="#000000" ForegroundText="light"/>
</Game>"##;
        let parsed = parse_game_config(config).unwrap();
        assert_eq!(parsed.display_name.as_deref(), Some("Forza Horizon 5"));
        assert_eq!(parsed.logos, vec!["Logo480.png", "Logo.png", "StoreLogo.png", "SmallLogo.png"]);
        assert_eq!(parse_game_config(&config.replace("DefaultDisplayName=\"Forza Horizon 5\"", "DefaultDisplayName=\"ms-resource:Name\"")).unwrap().display_name, None);
        assert!(parse_game_config("<Package/>").is_none(), "not a game's file");
    }

    #[test]
    fn tells_names_from_references() {
        assert_eq!(literal(" Halo Infinite ").as_deref(), Some("Halo Infinite"));
        assert_eq!(literal("ms-resource:AppName"), None);
        assert_eq!(literal("MS-RESOURCE://x/y"), None);
        assert_eq!(literal("@{Microsoft.Game_1.0_x64__8wekyb3d8bbwe?ms-resource://x}"), None);
        assert_eq!(literal("  "), None);
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        bytes
    }

    #[test]
    fn measures_pngs_and_knows_scaled_logos() {
        assert_eq!(png_size(&png(620, 300)), Some((620, 300)));
        assert_eq!(png_size(b"GIF89a.................."), None);
        assert_eq!(png_size(&png(10, 10)[..20]), None);
        assert!(logo_variant("logo.png", "logo", "png"));
        assert!(logo_variant("logo.scale-400.png", "logo", "png"));
        assert!(logo_variant("logo.targetsize-256_altform-unplated.png", "logo", "png"));
        assert!(!logo_variant("logo.scale-200_contrast-black.png", "logo", "png"));
        assert!(!logo_variant("logo480.png", "logo", "png"), "another logo");
        assert!(!logo_variant("logo.scale-200.jpg", "logo", "png"));
    }

    #[test]
    fn picks_the_largest_square_logo_inside_the_package() {
        let root = std::env::temp_dir().join(format!("nova-xbox-logos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Assets")).unwrap();
        std::fs::write(root.join("Assets").join("Logo.scale-100.png"), png(150, 150)).unwrap();
        std::fs::write(root.join("Assets").join("Logo.scale-400.png"), png(600, 600)).unwrap();
        std::fs::write(root.join("Assets").join("Logo.scale-400_contrast-white.png"), png(900, 900)).unwrap();
        std::fs::write(root.join("Assets").join("Wide.scale-400.png"), png(1240, 600)).unwrap();
        std::fs::write(root.join("StoreLogo.scale-400.png"), png(200, 200)).unwrap();
        std::fs::write(root.join("SmallLogo.png"), png(44, 44)).unwrap();
        let logos = ["Assets\\Logo.png", "StoreLogo.png", "SmallLogo.png", "Assets\\Wide.png", "..\\outside.png"].map(String::from);
        assert_eq!(best_logo(&root, &logos), Some(root.join("Assets").join("Logo.scale-400.png")));
        assert_eq!(best_logo(&root, &["SmallLogo.png".to_string()]), None, "too small for a cover");
        assert_eq!(best_logo(&root, &[]), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn games_are_packages_with_a_game_config_or_in_an_xbox_folder() {
        assert!(in_xbox_folder(Path::new("C:\\XboxGames\\Forza Horizon 5\\Content")));
        assert!(in_xbox_folder(Path::new("D:\\xboxgames\\Halo\\Content")));
        assert!(!in_xbox_folder(Path::new("C:\\Program Files\\WindowsApps\\5319275A.WhatsAppDesktop_2.2648.101.0_x64__cv1g1gvanyjgm")));

        let base = std::env::temp_dir().join(format!("nova-xbox-games-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("XboxGames").join("Forza Horizon 5").join("Content");
        let app = base.join("WindowsApps").join("Some.App");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(game.join("AppxManifest.xml"), MANIFEST).unwrap();
        std::fs::write(game.join("StoreLogo.scale-400.png"), png(200, 200)).unwrap();
        std::fs::write(app.join("AppxManifest.xml"), MANIFEST).unwrap();

        let found = game_of("Microsoft.624F8B84B80_3.441.1.0_x64__8wekyb3d8bbwe", &game.to_string_lossy(), "Forza Horizon 5").unwrap();
        assert_eq!((found.id.as_str(), found.name.as_str(), found.source), ("xbox:Microsoft.624F8B84B80_8wekyb3d8bbwe", "Forza Horizon 5", "xbox"));
        assert_eq!(found.launch, Launch::App("Microsoft.624F8B84B80_8wekyb3d8bbwe!Game".into()));
        assert_eq!(found.roots, vec![game.clone()]);
        assert_eq!(found.logo, Some(game.join("StoreLogo.scale-400.png")));
        assert!(super::super::valid_id(&found.id));
        // A name kept as a reference: the manifest's.
        let named = game_of("Microsoft.624F8B84B80_3.441.1.0_x64__8wekyb3d8bbwe", &game.to_string_lossy(), "ms-resource:Name").unwrap();
        assert_eq!(named.name, "Forza Horizon 5 & Friends");
        // An ordinary Store app: no game config, not in an Xbox folder.
        assert!(game_of("Some.App_1.0.0.0_x64__8wekyb3d8bbwe", &app.to_string_lossy(), "Some App").is_none());
        // With its game config it is one.
        std::fs::write(app.join("MicrosoftGame.config"), "<Game configVersion=\"1\"><ShellVisuals DefaultDisplayName=\"Some Game\"/></Game>").unwrap();
        assert!(game_of("Some.App_1.0.0.0_x64__8wekyb3d8bbwe", &app.to_string_lossy(), "@{x}").is_some());
        // A broken full name or a folder that is gone: nothing.
        assert!(game_of("Microsoft.624F8B84B80", &game.to_string_lossy(), "Forza").is_none());
        assert!(game_of("Microsoft.624F8B84B80_3.441.1.0_x64__8wekyb3d8bbwe", &base.join("gone").to_string_lossy(), "Forza").is_none());
        let _ = std::fs::remove_dir_all(&base);
    }
}
