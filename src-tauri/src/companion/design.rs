//! How NOVA looks on this PC, told to a connected phone that wants to look the same
//! ("Wie am PC" in the app). Read from the settings the Design Studio writes; nothing
//! here changes them. Old apps don't know the message and drop it.
//!
//! PRIVACY: only colours and numbers leave the PC. A wallpaper or an own picture is
//! neither sent nor named: the phone then draws its background from the accent.

use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

use super::protocol::{Design, DesignMaterial, DesignMotion};
use crate::storage::{self, Database};

/// The window's look, the dock's material, the island's motion: one design, three places.
const KEYS: [&str; 3] = ["nova.settings", "nova.dock", "nova.island"];
/// Nothing tells Rust when the Design Studio saves, so an open phone connection looks
/// again this often: three small reads, and only parsed when something really changed.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// NOVA's own accents by name (src/design/accent.ts).
const ACCENTS: [(&str, &str); 5] = [("purple", "#8b5cf6"), ("blue", "#3d7bff"), ("cyan", "#22d3ee"), ("emerald", "#10b981"), ("amber", "#f59e0b")];

/// One connection's view of the design: says when there is something to send.
#[derive(Default)]
pub struct Watch {
    looked: Option<Instant>,
    raw: [Option<String>; 3],
    sent: Option<Design>,
}

impl Watch {
    /// The design, right after the connect and whenever it changed since.
    pub fn changed<R: Runtime>(&mut self, app: &AppHandle<R>) -> Option<Design> {
        if self.looked.is_some_and(|at| at.elapsed() < LOOK_EVERY) {
            return None;
        }
        self.looked = Some(Instant::now());
        let raw = app.state::<Database>().with(|c| Ok([storage::kv_get(c, KEYS[0])?, storage::kv_get(c, KEYS[1])?, storage::kv_get(c, KEYS[2])?])).ok()?;
        if self.sent.is_some() && raw == self.raw {
            return None;
        }
        let design = read(&raw);
        self.raw = raw;
        if self.sent.as_ref() == Some(&design) {
            return None;
        }
        self.sent = Some(design.clone());
        Some(design)
    }
}

/// A colour as the protocol wants it ("#rrggbb", lower case), or nothing.
fn color(value: &Value) -> Option<String> {
    let text = value.as_str()?.to_ascii_lowercase();
    (text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())).then_some(text)
}

/// A whole number in `range`, or `fallback`.
fn number(value: &Value, range: std::ops::RangeInclusive<u8>, fallback: u8) -> u8 {
    value.as_f64().map_or(fallback, |n| n.round().clamp(f64::from(*range.start()), f64::from(*range.end())) as u8)
}

/// The accent in the window's part of the settings.
fn accent_of(window: &Value) -> String {
    let accent = match window["accent"]["kind"].as_str() {
        Some("preset") => ACCENTS.iter().find(|(id, _)| window["accent"]["id"] == *id).map(|(_, hex)| (*hex).to_string()),
        Some(_) => color(&window["accent"]["color"]),
        None => None,
    };
    accent.unwrap_or_else(|| ACCENTS[0].1.into())
}

/// NOVA's accent now ("#rrggbb"), from its settings as they are saved ("nova.settings").
pub fn accent(settings: Option<&str>) -> String {
    let settings = settings.and_then(|text| serde_json::from_str::<Value>(text).ok()).unwrap_or(Value::Null);
    accent_of(&settings["state"])
}

/// Anything missing or broken falls back to NOVA's default, as in the window itself.
fn read(raw: &[Option<String>; 3]) -> Design {
    let [settings, dock, island] = raw.each_ref().map(|text| text.as_deref().and_then(|t| serde_json::from_str::<Value>(t).ok()).unwrap_or(Value::Null));
    let window = &settings["state"];
    // A picture (the wallpaper or an own one) covers the gradient on the PC.
    let picture = window["wallpaperBackdrop"].as_bool().unwrap_or(true) || window["backdropImage"].is_string();
    let mut backdrop: Vec<String> = Vec::new();
    if !picture {
        backdrop = window["backdropGradient"]["colors"].as_array().map(|list| list.iter().filter_map(color).take(4).collect()).unwrap_or_default();
    }
    if backdrop.len() < 2 {
        backdrop.clear();
    }
    Design {
        accent: accent_of(window),
        material: serde_json::from_value::<DesignMaterial>(dock["look"]["material"].clone()).unwrap_or_default(),
        corners: number(&window["cornerScale"], 60..=150, 100),
        motion: serde_json::from_value::<DesignMotion>(island["motion"]["style"].clone()).unwrap_or_default(),
        backdrop,
        glass_tint: color(&window["glassTint"]),
        glass_opacity: number(&window["glassOpacity"], 0..=100, 50),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design(settings: &str, dock: &str, island: &str) -> Design {
        read(&[settings, dock, island].map(|text| (!text.is_empty()).then(|| text.to_string())))
    }

    #[test]
    fn reads_what_the_design_studio_saved() {
        let settings = r##"{"state":{"accent":{"kind":"custom","color":"#8FB6FF"},"wallpaperBackdrop":false,"backdropImage":null,
            "backdropGradient":{"colors":["#3d5661","#0d0f12","#22262b","#0a0b0d"],"style":"mesh","angle":135,"presetId":null},
            "glassOpacity":54,"glassTint":"#46525a","cornerScale":112},"version":9}"##;
        let found = design(settings, r#"{"enabled":true,"look":{"material":"frost"}}"#, r#"{"motion":{"style":"soft","speed":100}}"#);
        assert_eq!(
            found,
            Design {
                accent: "#8fb6ff".into(),
                material: DesignMaterial::Frost,
                corners: 112,
                motion: DesignMotion::Soft,
                backdrop: ["#3d5661", "#0d0f12", "#22262b", "#0a0b0d"].map(String::from).to_vec(),
                glass_tint: Some("#46525a".into()),
                glass_opacity: 54,
            }
        );
    }

    #[test]
    fn a_new_or_broken_store_gives_novas_default() {
        let plain = design("", "", "");
        assert_eq!((plain.accent.as_str(), plain.material, plain.corners, plain.motion), ("#8b5cf6", DesignMaterial::Glass, 100, DesignMotion::Springy));
        assert!(plain.backdrop.is_empty() && plain.glass_tint.is_none());
        let broken = r##"{"state":{"accent":{"kind":"custom","color":"red"},"cornerScale":9000,"glassOpacity":-4,"glassTint":"url(x)","wallpaperBackdrop":false,"backdropGradient":{"colors":["#000000","nope"]}}}"##;
        let found = design(broken, r#"{"look":{"material":"wood"}}"#, "[]");
        assert_eq!((found.accent.as_str(), found.corners, found.glass_opacity, found.glass_tint), ("#8b5cf6", 150, 0, None));
        assert!(found.backdrop.is_empty(), "one colour is no background");
    }

    #[test]
    fn a_picture_is_never_sent_or_named() {
        let settings = r##"{"state":{"accent":{"kind":"wallpaper","color":"#22aa88"},"wallpaperBackdrop":false,"backdropImage":"C:\\Users\\me\\holiday.png","backdropGradient":{"colors":["#111111","#222222"]}}}"##;
        let found = design(settings, "", "");
        assert_eq!(found.accent, "#22aa88");
        assert!(found.backdrop.is_empty());
        assert!(!serde_json::to_string(&found).unwrap().contains("holiday"));
    }

    #[test]
    fn knows_novas_named_accents() {
        for (id, hex) in ACCENTS {
            assert_eq!(design(&format!(r#"{{"state":{{"accent":{{"kind":"preset","id":"{id}"}}}}}}"#), "", "").accent, hex);
        }
    }
}
