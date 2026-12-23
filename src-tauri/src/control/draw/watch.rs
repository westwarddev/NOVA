//! Waiting for what was drawn to show, and telling what came instead of it: a PC that is busy shows
//! a stroke a good while after it was drawn, and one that is taken for lost is drawn twice.

use std::time::{Duration, Instant};

use super::pixels::{self, apart, Picture, Rgb, Spot};
use super::Hands;
use crate::control::input;

/// How long to go on looking.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// Up to so many pixels are nothing.
    pub least: usize,
    /// When nothing at all comes.
    pub silent: Duration,
    /// When something came, and since then nothing any more.
    pub still: Duration,
}

/// After a stroke. So many pixels change without one: what the pen would draw shows under the
/// pointer, and no longer where it was before.
pub const STROKE: Patience = Patience { least: 800, silent: Duration::from_millis(700), still: Duration::from_millis(400) };
/// With the pointer beside the canvas every pixel counts.
pub const CHANGE: Patience = Patience { least: 0, ..STROKE };
/// A canvas on which something always moves.
const MOST: Duration = Duration::from_millis(2500);
/// A PC that has no time for NOVA either hasn't had any for the app: time alone says little then.
const LOOKS: u32 = 5;
const AGAIN: Duration = Duration::from_millis(30);

/// Looks until the canvas is `good`, or until no more is to be expected.
pub fn watch(hands: &mut dyn Hands, before: &Picture, patience: Patience, good: &dyn Fn(&Picture) -> bool) -> Result<Picture, String> {
    let begun = Instant::now();
    let (mut changed, mut looks) = (begun, 1);
    let mut now = hands.look()?;
    while !good(&now) {
        let came = now.differing(before) > patience.least;
        let enough = changed.elapsed() >= if came { patience.still } else { patience.silent } || begun.elapsed() >= MOST;
        if enough && looks >= LOOKS {
            break;
        }
        input::pause(AGAIN)?;
        let next = hands.look()?;
        looks += 1;
        if next.differing(&now) > 0 {
            changed = Instant::now();
        }
        now = next;
    }
    Ok(now)
}

/// The canvas once it is as it should be, or once nothing changes any more.
pub fn until(hands: &mut dyn Hands, good: &dyn Fn(&Picture) -> bool) -> Result<Picture, String> {
    let now = hands.look()?;
    if good(&now) { Ok(now) } else { watch(hands, &now, CHANGE, good) }
}

/// The canvas once nothing changes any more.
pub fn still(hands: &mut dyn Hands) -> Result<Picture, String> {
    let now = hands.look()?;
    watch(hands, &now, Patience { silent: CHANGE.still, ..CHANGE }, &|_| false)
}

/// The longest piece of a path, in pixels, that isn't there.
pub fn hole(path: &[Spot], there: impl Fn(Spot) -> bool) -> f64 {
    const STEP: f64 = 5.0;
    let (mut longest, mut now) = (0, 0);
    for spot in pixels::along(path, STEP) {
        now = if there(spot) { 0 } else { now + 1 };
        longest = longest.max(now);
    }
    f64::from(longest) * STEP
}

/// Whether something came all along the path, whatever its colour: then the stroke arrived, and only
/// the colour (of all of it, or of its beginning) can be the wrong one.
pub fn all_along(path: &[Spot], before: &Picture, now: &Picture) -> bool {
    let came = |(x, y): Spot| [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().any(|(dx, dy)| matches!((before.at((x + dx, y + dy)), now.at((x + dx, y + dy))), (Some(was), Some(is)) if apart(was, is) > 24.0));
    hole(path, came) <= 10.0
}

/// The one colour a stroke has that was drawn in another one than expected.
pub fn other_colour(path: &[Spot], before: &Picture, now: &Picture) -> Option<Rgb> {
    let spots = pixels::along(path, 5.0);
    let came: Vec<Rgb> = spots.iter().filter_map(|spot| Some((before.at(*spot)?, now.at(*spot)?))).filter(|(was, is)| apart(*was, *is) > 24.0).map(|(_, is)| is).collect();
    let colour = *came.get(came.len() / 2)?;
    let alike = came.iter().filter(|c| apart(**c, colour) < 24.0).count();
    (alike * 10 >= spots.len() * 8).then_some(colour)
}

/// Whether the paint bucket was still in hand: the colour is where no stroke of this width went.
pub fn flooded(path: &[Spot], colour: Option<Rgb>, width: f64, before: &Picture, now: &Picture) -> bool {
    let Some(colour) = colour else { return false };
    // As much as the pen shows under the pointer.
    const FEW: usize = 400;
    let new = |i: usize| {
        let c = |picture: &Picture| [picture.rgba[i * 4], picture.rgba[i * 4 + 1], picture.rgba[i * 4 + 2]];
        apart(c(now), colour) < 24.0 && apart(c(before), colour) >= 24.0
    };
    if (before.width, before.height) != (now.width, now.height) {
        return false;
    }
    let came: Vec<usize> = (0..now.rgba.len() / 4).filter(|i| new(*i)).collect();
    if came.len() <= FEW {
        return false;
    }
    // Even a pen that is thicker than it should be stays near the path.
    let reach = (width * 1.5) as i32 + 8;
    let mut near = vec![false; now.rgba.len() / 4];
    for (x, y) in pixels::along(path, f64::from(reach) / 2.0) {
        let (x, y) = (x - now.left, y - now.top);
        for row in (y - reach).max(0)..(y + reach + 1).min(now.height) {
            let (from, to) = ((x - reach).clamp(0, now.width), (x + reach + 1).clamp(0, now.width));
            near[(row * now.width + from) as usize..(row * now.width + to) as usize].fill(true);
        }
    }
    came.iter().filter(|i| !near[**i]).count() > FEW
}
