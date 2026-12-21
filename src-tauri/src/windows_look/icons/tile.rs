//! A logo in a glass tile.

use super::glass::{paint, smooth, Color, Glass, Look, Rounded, Style, TintFrom};
use super::picture::{blur, Picture};

/// Icons that Windows only has tiny are enlarged at most this much: a small sharp logo looks
/// better in a large tile than a big soft one.
const MOST_ENLARGED: f32 = 3.4;

/// An icon as the tiles need it: cut to what is visible, with its color and its build.
#[derive(Debug, Clone, PartialEq)]
pub struct Logo {
    picture: Picture,
    /// The color it is mostly made of; gray for black, white and gray logos.
    pub color: Color,
    /// How much of its square it covers: a full picture 1, a circle 0.79, a thin sign less.
    filled: f32,
}

impl Logo {
    pub fn new(picture: &Picture) -> Self {
        let picture = picture.trimmed();
        let filled = picture.pixels.iter().map(|px| px[3]).sum::<f32>() / (picture.size * picture.size).max(1) as f32;
        Self { color: main_color(&picture), filled, picture }
    }

    /// The same logo with no more pixels than the preview needs.
    pub fn light(mut self, most: usize) -> Self {
        if self.picture.size > most {
            self.picture = self.picture.scaled(most);
        }
        self
    }

    /// A square picture without see-through parts, like most games have.
    fn is_picture(&self) -> bool {
        self.filled > 0.965
    }

    /// Also app icons that are a rounded square already: a round tile hides their corners.
    fn can_fill(&self, look: &Look) -> bool {
        self.is_picture() || (self.filled > 0.925 && look.corners >= 35)
    }
}

/// The hue most of the vivid parts share; a plain average of a colorful logo would be mud.
fn main_color(picture: &Picture) -> Color {
    const HUES: usize = 24;
    let mut sums = [[0.0f32; 4]; HUES];
    let mut gray = [0.0f32; 2];
    let step = (picture.size / 64).max(1);
    for y in (0..picture.size).step_by(step) {
        for x in (0..picture.size).step_by(step) {
            let px = picture.pixels[y * picture.size + x];
            if px[3] < 0.3 {
                continue;
            }
            let c = [px[0] / px[3], px[1] / px[3], px[2] / px[3]];
            let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let vivid = if max > 0.0 { (max - min) / max } else { 0.0 };
            gray[0] += (max + min) / 2.0 * px[3];
            gray[1] += px[3];
            // Dark corners have strong hues nobody sees.
            let weight = px[3] * vivid * vivid * max;
            if weight < 0.01 {
                continue;
            }
            let span = max - min;
            let hue = if max == c[0] { (c[1] - c[2]) / span } else if max == c[1] { 2.0 + (c[2] - c[0]) / span } else { 4.0 + (c[0] - c[1]) / span };
            let bin = ((hue.rem_euclid(6.0) / 6.0 * HUES as f32) as usize).min(HUES - 1);
            for (sum, part) in sums[bin].iter_mut().zip([c[0] * weight, c[1] * weight, c[2] * weight, weight]) {
                *sum += part;
            }
        }
    }
    let around = |bin: usize| [HUES - 1, 0, 1].map(|by| sums[(bin + by) % HUES]);
    let best = (0..HUES).max_by(|a, b| {
        let of = |bin: usize| around(bin).iter().map(|s| s[3]).sum::<f32>();
        of(*a).total_cmp(&of(*b))
    });
    let mut sum = [0.0f32; 4];
    for part in around(best.unwrap_or(0)) {
        (0..4).for_each(|i| sum[i] += part[i]);
    }
    if sum[3] < gray[1] * 0.02 || sum[3] <= 0.0 {
        // No color to speak of: cool gray, a little lighter for a light logo.
        let light = if gray[1] > 0.0 { gray[0] / gray[1] } else { 0.5 };
        return [0.52 + 0.16 * light, 0.57 + 0.16 * light, 0.66 + 0.16 * light];
    }
    [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3]]
}

/// The tile's outline in a picture of `size` pixels, on whole pixels so its sides are crisp.
fn outline(size: usize, look: &Look) -> Rounded {
    let margin = if size < 24 { 0.0 } else { (size as f32 * 0.052).round().max(1.0) };
    let side = size as f32 - 2.0 * margin;
    Rounded::new(margin, margin, side, side, f32::from(look.corners) / 100.0)
}

/// The glass a logo gets in this look.
pub fn glass_for(look: &Look, logo: Option<Color>) -> Glass {
    let tint = match look.tint {
        TintFrom::None => None,
        TintFrom::Logo => logo,
        TintFrom::Accent | TintFrom::Wallpaper => super::glass::color(&look.color),
    };
    // Colored glass without a color would be gray glass; then it is the logo's after all.
    let tint = if look.style == Style::Color { tint.or(logo) } else { tint };
    Glass { style: look.style, tint, strength: f32::from(look.strength) / 100.0 }
}

/// Draws the tile for one size of the icon.
pub fn draw(logo: Option<&Logo>, look: &Look, size: usize) -> Picture {
    let mut canvas = Picture::new(size);
    let glass = glass_for(look, logo.map(|logo| logo.color));
    let shape = outline(size, look);
    let shadow = if size < 24 { 0.0 } else { glass.shadow() };
    let covered = paint(&mut canvas, &glass, &shape, |x, y| shape.edge(x, y), shadow);
    let Some(logo) = logo else { return canvas };

    let side = shape.width;
    let fills = look.fill && logo.can_fill(look);
    let wanted = if fills {
        side
    } else {
        // Tiny tiles need a larger logo to be told apart; a full square looks bigger than a
        // circle of the same width, a thin sign smaller.
        let share = f32::from(look.logo) / 100.0 + (1.0 - smooth(16.0, 40.0, size as f32)) * 0.10;
        let balance = 1.03 - 0.10 * smooth(0.72, 1.0, logo.filled);
        (side * (share * balance).min(0.94)).min(logo.picture.size as f32 * MOST_ENLARGED)
    };
    let width = wanted.round().max(1.0) as usize;
    // Same room on both sides: an odd difference would put it half a pixel off.
    let width = if (size - width.min(size)) % 2 == 1 && !fills { width.saturating_sub(1).max(1) } else { width.min(size) };
    let at = (size - width) / 2;
    let picture = logo.picture.scaled(width);
    let frame = Rounded::new(at as f32, at as f32, width as f32, width as f32, if logo.is_picture() { 0.36 } else { 0.0 });
    // Full pictures get soft corners inside the tile; everything else keeps its own outline.
    let cut = |x: usize, y: usize| if logo.is_picture() && !fills { (0.5 - frame.edge(x as f32 + 0.5, y as f32 + 0.5).distance).clamp(0.0, 1.0) } else { 1.0 };

    if !fills && size >= 32 {
        let mut below = vec![0.0f32; size * size];
        let drop = (size as f32 * 0.022).round() as usize;
        for y in 0..width {
            for x in 0..width {
                let row = at + y + drop;
                if row < size {
                    below[row * size + at + x] = picture.pixels[y * width + x][3] * cut(at + x, at + y);
                }
            }
        }
        blur(&mut below, size, size as f32 * 0.016);
        for (spot, dark) in below.iter().enumerate() {
            canvas.over(spot, [0.0; 3], dark * glass.shadow() * covered[spot]);
        }
    }
    for y in 0..width {
        for x in 0..width {
            let spot = (at + y) * size + at + x;
            let amount = cut(at + x, at + y) * if fills { covered[spot] } else { 1.0 };
            canvas.over_pixel(spot, picture.pixels[y * width + x], amount);
        }
    }
    if fills {
        // The picture lies under the glass: light from above and the rim go over it once more.
        let rim = (size as f32 * 0.0115).max(1.0);
        for (spot, cover) in covered.iter().enumerate().filter(|(_, cover)| **cover > 0.0) {
            let (x, y) = ((spot % size) as f32 + 0.5, (spot / size) as f32 + 0.5);
            let here = shape.edge(x, y);
            canvas.over(spot, [1.0; 3], 0.16 * (1.0 - smooth(0.0, 0.42, (y - shape.top) / side)) * cover);
            let (color, strength) = glass.rim(here.out);
            canvas.over(spot, color, strength * (1.0 - smooth(rim - 0.5, rim + 0.6, (-here.distance).max(0.0))) * cover);
        }
    }
    canvas
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A logo in one color: a circle, or the whole square.
    pub fn sample(color: Color, round: bool) -> Logo {
        let mut picture = Picture::new(64);
        for at in 0..64 * 64 {
            let (x, y) = ((at % 64) as f32 - 31.5, (at / 64) as f32 - 31.5);
            if !round || x * x + y * y < 32.0 * 32.0 {
                picture.over(at, color, 1.0);
            }
        }
        Logo::new(&picture)
    }

    #[test]
    fn finds_the_color_people_would_name() {
        let orange = sample([1.0, 0.5, 0.0], true);
        assert!((orange.color[0] - 1.0).abs() < 0.02 && (orange.color[1] - 0.5).abs() < 0.02);
        // Mostly white with a red sign: red.
        let mut picture = Picture::new(64);
        (0..64 * 64).for_each(|at| picture.over(at, if at % 64 < 10 { [0.9, 0.1, 0.1] } else { [1.0; 3] }, 1.0));
        let red = main_color(&picture);
        assert!(red[0] > 0.8 && red[1] < 0.2, "{red:?}");
        // Black and white: calm gray.
        let gray = sample([0.05, 0.05, 0.05], true).color;
        assert!(gray.iter().all(|c| (0.4..0.9).contains(c)), "{gray:?}");
    }

    #[test]
    fn every_look_gives_a_whole_tile_in_every_size() {
        let logos = [sample([1.0, 0.5, 0.0], true), sample([0.1, 0.2, 0.9], false)];
        for style in Style::ALL {
            for (logo, fill) in logos.iter().zip([false, true]) {
                for size in super::super::picture::ICON_SIZES {
                    let look = Look { style, fill, ..Look::default() };
                    let tile = draw(Some(logo), &look, size);
                    assert_eq!(tile.pixels.len(), size * size);
                    assert!(tile.pixels.iter().flatten().all(|c| c.is_finite() && *c >= -0.001 && *c <= 1.001), "{style:?} {size}");
                    // The logo sits in the middle, and the corners stay free.
                    let middle = tile.pixels[size / 2 * size + size / 2];
                    assert!((middle[0] - logo.color[0]).abs() < 0.12 && middle[3] > 0.95, "{style:?} {size} {middle:?}");
                    assert!(tile.pixels[0][3] < 0.3, "{style:?} {size}");
                }
            }
        }
    }

    #[test]
    fn a_picture_fills_the_tile_only_when_asked() {
        let picture = sample([0.1, 0.2, 0.9], false);
        let look = Look { style: Style::Graphite, ..Look::default() };
        let spot = 128 * 256 + 24;
        let (lying, filling) = (draw(Some(&picture), &look, 256), draw(Some(&picture), &Look { fill: true, ..look.clone() }, 256));
        assert!(lying.pixels[spot][2] < 0.4, "{:?}", lying.pixels[spot]);
        assert!(filling.pixels[spot][2] > 0.8, "{:?}", filling.pixels[spot]);
        // A round logo never does: it would be cut off.
        let round = sample([0.1, 0.2, 0.9], true);
        assert_eq!(draw(Some(&round), &look, 64), draw(Some(&round), &Look { fill: true, ..look }, 64));
    }

    #[test]
    fn a_tiny_icon_is_not_blown_up() {
        let tiny = Logo::new(&sample([1.0, 0.5, 0.0], true).picture.scaled(16));
        let tile = draw(Some(&tiny), &Look { logo: 88, ..Look::default() }, 256);
        let orange = tile.pixels[128 * 256..129 * 256].iter().filter(|px| px[3] > 0.97 && px[0] > 0.8).count();
        assert!((40..=60).contains(&orange), "{orange}");
    }
}
