//! Whether anyone can see a display's widgets. If not, they sleep: no timers, no drawing.

/// A rectangle on the screen: left, top, right, bottom (physical px).
pub type Span = (i32, i32, i32, i32);

/// Whether any part of `rect` still shows with `covers` lying over it.
fn shows(rect: Span, covers: &[Span]) -> bool {
    if rect.0 >= rect.2 || rect.1 >= rect.3 {
        return false;
    }
    let Some((cover, rest)) = covers.split_first() else { return true };
    let (left, top, right, bottom) = (rect.0.max(cover.0), rect.1.max(cover.1), rect.2.min(cover.2), rect.3.min(cover.3));
    if left >= right || top >= bottom {
        return shows(rect, rest);
    }
    // What is left around the covered part, in up to four pieces.
    shows((rect.0, rect.1, rect.2, top), rest) || shows((rect.0, bottom, rect.2, rect.3), rest) || shows((rect.0, top, left, bottom), rest) || shows((right, top, rect.2, bottom), rest)
}

/// What decides whether a display's widgets are awake.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scene {
    /// Being arranged, or shown for a moment: always awake.
    pub attended: bool,
    /// Nobody is there: the session is locked.
    pub locked: bool,
    /// A game or a video fills this display.
    pub fullscreen: bool,
    /// Windows was asked for the desktop: nothing lies over it.
    pub raised: bool,
}

pub fn awake(scene: Scene, widgets: &[Span], covers: &[Span]) -> bool {
    if scene.attended {
        return true;
    }
    if scene.locked || (scene.fullscreen && !scene.raised) {
        return false;
    }
    // Not told yet where they are (the page is still drawing): awake, or they never would be.
    scene.raised || widgets.is_empty() || widgets.iter().any(|widget| shows(*widget, covers))
}

/// Whether the pointer is on one of the widgets.
pub fn on_any(widgets: &[Span], (x, y): (i32, i32)) -> bool {
    widgets.iter().any(|w| x >= w.0 && x < w.2 && y >= w.1 && y < w.3)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOCK: Span = (1500, 40, 1880, 260);
    const NOTE: Span = (40, 40, 340, 300);

    #[test]
    fn a_widget_shows_until_windows_cover_all_of_it() {
        assert!(shows(CLOCK, &[]));
        assert!(!shows(CLOCK, &[(0, 0, 1920, 1032)]));
        // Two windows side by side (snapped) cover it together.
        assert!(!shows((900, 100, 1000, 200), &[(0, 0, 960, 1032), (960, 0, 1920, 1032)]));
        // A gap of one pixel between them shows a bit of it.
        assert!(shows((900, 100, 1000, 200), &[(0, 0, 959, 1032), (960, 0, 1920, 1032)]));
        assert!(shows(CLOCK, &[(0, 0, 1700, 1032), (1600, 100, 1920, 1032)]));
        assert!(!shows((10, 10, 10, 40), &[]));
    }

    #[test]
    fn sleeps_only_when_nobody_can_see_any_of_them() {
        let scene = Scene::default();
        assert!(awake(scene, &[CLOCK, NOTE], &[(1000, 0, 1920, 1032)]));
        assert!(!awake(scene, &[CLOCK, NOTE], &[(0, 0, 1920, 1032)]));
        assert!(awake(scene, &[], &[(0, 0, 1920, 1032)]));
    }

    #[test]
    fn games_and_the_lock_screen_put_them_to_sleep_the_desktop_wakes_them() {
        assert!(!awake(Scene { fullscreen: true, ..Scene::default() }, &[CLOCK], &[]));
        assert!(!awake(Scene { locked: true, raised: true, ..Scene::default() }, &[CLOCK], &[]));
        assert!(awake(Scene { raised: true, fullscreen: true, ..Scene::default() }, &[CLOCK], &[(0, 0, 1920, 1080)]));
        assert!(awake(Scene { attended: true, locked: true, fullscreen: true, raised: false }, &[CLOCK], &[(0, 0, 1920, 1080)]));
    }

    #[test]
    fn clicks_reach_the_widgets_only() {
        assert!(on_any(&[CLOCK, NOTE], (1600, 100)) && on_any(&[CLOCK, NOTE], (40, 40)));
        assert!(!on_any(&[CLOCK, NOTE], (800, 500)) && !on_any(&[CLOCK], (1880, 100)));
    }
}
