//! What stands on the desktop: the widgets of each display, checked, kept and taken back.
//! The same shapes as src/features/desktop/types.ts. Where a widget goes on a display of
//! another size is the page's math (layout.ts); here it is only numbers.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The display that is the main one, whichever that is.
pub const MAIN: &str = "main";
/// Displays remembered, the unplugged ones included.
const MOST_DISPLAYS: usize = 12;
const MOST_WIDGETS: usize = 24;
/// A widget's settings beyond this (as JSON) are dropped.
const MOST_CONFIG: usize = 4096;
/// Steps back that are remembered (until NOVA ends).
const MOST_STEPS: usize = 60;
/// Changes about the same thing closer together than this are one step (a held arrow key).
const MERGE: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    #[default]
    Glass,
    Bare,
    Kiln,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    S,
    #[default]
    M,
    L,
    Xl,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub style: Style,
    #[serde(default)]
    pub size: Size,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub config: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub area: Area,
    pub widgets: Vec<Widget>,
}

pub type Displays = BTreeMap<String, Layout>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DesktopPrefs {
    /// Off until the user turns it on.
    pub enabled: bool,
    pub displays: Displays,
}

/// "main", or "mon-" and the display's own sixteen hex digits (see `key_of`).
pub fn is_display(key: &str) -> bool {
    key == MAIN || key.strip_prefix("mon-").is_some_and(|rest| rest.len() == 16 && rest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// A display's key from its device path: the same display at the same port is known again.
pub fn key_of(device: &str) -> String {
    // FNV-1a: short, and the same in every run.
    let hash = device.to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("mon-{hash:016x}")
}

impl Widget {
    fn valid(&self) -> bool {
        crate::storage::is_identifier(&self.id, 40)
            && !self.kind.is_empty()
            && self.kind.len() <= 40
            && self.kind.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite())
    }

    fn sanitized(mut self, area: Area) -> Self {
        self.w = self.w.round().clamp(40.0, 4000.0);
        self.h = self.h.round().clamp(30.0, 4000.0);
        self.x = self.x.round().min(area.w - self.w).max(0.0);
        self.y = self.y.round().min(area.h - self.h).max(0.0);
        let small = serde_json::to_string(&self.config).is_ok_and(|json| json.len() <= MOST_CONFIG);
        if !self.config.is_object() || !small {
            self.config = Value::Object(serde_json::Map::new());
        }
        self
    }
}

impl Layout {
    /// As it can be kept; `None` for an area that is no screen.
    fn sanitized(self, ids: &mut HashSet<String>) -> Option<Self> {
        let area = Area { w: self.area.w.round(), h: self.area.h.round() };
        if !(area.w.is_finite() && area.h.is_finite()) || area.w < 200.0 || area.h < 150.0 || area.w > 20_000.0 || area.h > 20_000.0 {
            return None;
        }
        // The dock's widgets once each, as in the dock; the desktop's own ("wall-…") as often as one likes.
        let mut kinds = HashSet::new();
        let widgets = self.widgets.into_iter().filter(|w| w.valid() && ids.insert(w.id.clone()) && (w.kind.starts_with("wall-") || kinds.insert(w.kind.clone()))).take(MOST_WIDGETS).map(|w| w.sanitized(area)).collect();
        Some(Layout { area, widgets })
    }
}

pub fn sanitized(displays: Displays) -> Displays {
    let mut ids = HashSet::new();
    displays.into_iter().filter(|(key, _)| is_display(key)).filter_map(|(key, layout)| layout.sanitized(&mut ids).map(|layout| (key, layout))).take(MOST_DISPLAYS).collect()
}

impl DesktopPrefs {
    pub fn sanitized(self) -> Self {
        DesktopPrefs { enabled: self.enabled, displays: sanitized(self.displays) }
    }

    pub fn widgets(&self) -> impl Iterator<Item = &Widget> {
        self.displays.values().flat_map(|layout| &layout.widgets)
    }

    /// Switched on, and there is something to show.
    pub fn in_use(&self) -> bool {
        self.enabled && self.widgets().next().is_some()
    }
}

// ---------------------------------------------------------------------------
// One widget, one set of data
// ---------------------------------------------------------------------------

/// Under which widget's id each kind keeps its data: the dock's widget of that kind where there
/// is one, else the desktop's (the first, when two displays show it). So the note on the desktop
/// and the one in the dock are the same note.
pub fn data_ids<'a>(dock: impl IntoIterator<Item = (&'a str, &'a str)>, desktop: &DesktopPrefs) -> BTreeMap<String, String> {
    let mut ids = BTreeMap::new();
    for (kind, id) in dock {
        ids.entry(kind.to_string()).or_insert_with(|| id.to_string());
    }
    for widget in desktop.widgets().filter(|w| !w.kind.starts_with("wall-")) {
        ids.entry(widget.kind.clone()).or_insert_with(|| widget.id.clone());
    }
    ids
}

// ---------------------------------------------------------------------------
// Back and forth
// ---------------------------------------------------------------------------

/// The steps taken since NOVA started, on the desktop and in the studio alike.
#[derive(Default)]
pub struct Steps {
    past: Vec<Displays>,
    future: Vec<Displays>,
    last: Option<(String, Instant)>,
}

impl Steps {
    /// A change is about to replace `before`; `tag` says what it is about.
    pub fn take(&mut self, before: &Displays, tag: Option<&str>, now: Instant) {
        let merges = matches!((&self.last, tag), (Some((last, at)), Some(tag)) if last == tag && now.duration_since(*at) < MERGE);
        if !merges {
            self.past.push(before.clone());
            if self.past.len() > MOST_STEPS {
                self.past.remove(0);
            }
        }
        self.future.clear();
        self.last = tag.map(|tag| (tag.to_string(), now));
    }

    /// The displays one step back (or forth again), or `None` when there is none.
    pub fn step(&mut self, now: &Displays, back: bool) -> Option<Displays> {
        let (from, to) = if back { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        let next = from.pop()?;
        to.push(now.clone());
        self.last = None;
        Some(next)
    }

    pub fn can(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.future.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn widget(id: &str, kind: &str) -> Widget {
        Widget { id: id.into(), kind: kind.into(), style: Style::Glass, size: Size::M, x: 10.0, y: 10.0, w: 300.0, h: 200.0, config: json!({}) }
    }

    fn layout(widgets: Vec<Widget>) -> Layout {
        Layout { area: Area { w: 1600.0, h: 860.0 }, widgets }
    }

    fn prefs(widgets: Vec<Widget>) -> DesktopPrefs {
        DesktopPrefs { enabled: true, displays: BTreeMap::from([(MAIN.to_string(), layout(widgets))]) }
    }

    #[test]
    fn off_and_empty_until_the_user_wants_it() {
        assert_eq!(serde_json::from_str::<DesktopPrefs>("{}").unwrap(), DesktopPrefs::default());
        assert!(!DesktopPrefs::default().enabled);
    }

    #[test]
    fn in_use_means_on_and_not_empty() {
        assert!(prefs(vec![widget("d-a", "note")]).in_use());
        assert!(!prefs(vec![]).in_use());
        assert!(!DesktopPrefs { enabled: false, ..prefs(vec![widget("d-a", "note")]) }.in_use());
    }

    #[test]
    fn reads_what_the_page_writes_and_keeps_it() {
        let raw = json!({ "enabled": true, "displays": { "main": { "area": { "w": 1536, "h": 816 }, "widgets": [
            { "id": "d-wall-clock-x1", "kind": "wall-clock", "style": "kiln", "size": "xl", "x": 24, "y": 24.4, "w": 700, "h": 300, "config": { "face": "punkte" } }
        ] } } });
        let read = serde_json::from_value::<DesktopPrefs>(raw).unwrap().sanitized();
        let clock = &read.displays[MAIN].widgets[0];
        assert_eq!((clock.style, clock.size, clock.y), (Style::Kiln, Size::Xl, 24.0));
        let again: DesktopPrefs = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        assert_eq!(again.sanitized(), read);
    }

    #[test]
    fn drops_what_cannot_be_kept() {
        let mut far = widget("d-a", "note");
        far.x = 9000.0;
        far.config = json!({ "long": "x".repeat(5000) });
        let mut endless = widget("d-b", "todo");
        endless.w = f64::NAN;
        let list = vec![far, endless, widget("d-a", "weather"), widget("d-c", "note"), widget("bad id", "calc"), widget("d-d", "Bad"), widget("d-e", "wall-clock"), widget("d-f", "wall-clock")];
        let read = prefs(list).sanitized();
        let kept = &read.displays[MAIN].widgets;
        // The first note, and both clocks.
        assert_eq!(kept.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(), ["d-a", "d-e", "d-f"]);
        assert_eq!((kept[0].x, &kept[0].config), (1300.0, &json!({})));
        let mut odd = prefs(vec![]);
        odd.displays.insert("../x".into(), layout(vec![]));
        odd.displays.insert("mon-0123456789abcdef".into(), Layout { area: Area { w: 0.0, h: 0.0 }, widgets: vec![] });
        assert_eq!(odd.sanitized().displays.len(), 1);
    }

    #[test]
    fn a_display_has_the_same_key_every_time() {
        let key = key_of(r"\\?\DISPLAY#GSM5B08#5&22d1b0d&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}");
        assert!(is_display(&key));
        assert_eq!(key, key_of(r"\\?\display#gsm5b08#5&22D1B0D&0&uid4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"));
        assert_ne!(key, key_of("another"));
        assert!(!is_display("mon-XYZ") && !is_display(""));
    }

    #[test]
    fn the_dock_and_the_desktop_share_a_widgets_data() {
        let desktop = prefs(vec![widget("d-note", "note"), widget("d-todo", "todo"), widget("d-clock", "wall-clock")]);
        let alone = data_ids([], &desktop);
        assert_eq!(alone, BTreeMap::from([("note".into(), "d-note".into()), ("todo".into(), "d-todo".into())]));
        let both = data_ids([("note", "note-1"), ("cpu", "cpu-1")], &desktop);
        assert_eq!(both["note"], "note-1");
    }

    #[test]
    fn steps_back_and_forth() {
        let start = Instant::now();
        let states: Vec<Displays> = (0..4).map(|i| prefs(vec![widget(&format!("d-{i}"), "note")]).displays).collect();
        let mut steps = Steps::default();
        assert_eq!(steps.can(), (false, false));
        steps.take(&states[0], None, start);
        // Two quick steps with the arrow key are one.
        steps.take(&states[1], Some("nudge:d-1"), start);
        steps.take(&states[2], Some("nudge:d-1"), start + Duration::from_millis(100));
        assert_eq!(steps.step(&states[3], true).as_ref(), Some(&states[1]));
        assert_eq!(steps.step(&states[1], true).as_ref(), Some(&states[0]));
        assert_eq!(steps.step(&states[0], true), None);
        assert_eq!(steps.step(&states[0], false).as_ref(), Some(&states[1]));
        assert_eq!(steps.can(), (true, true));
        // Something new: what was taken back is gone.
        steps.take(&states[1], None, start);
        assert_eq!(steps.can(), (true, false));
    }
}
