//! A folder of glass: a back with its tab, a sheet of paper that peeks out, and the front with a
//! sign on it. Made of the same materials as the tiles, so both go together on one desktop.

use super::super::icons::glass::{at_brightness, color, luminance, mix, paint, smooth, Edge, Glass, Rounded, Style};
use super::super::icons::picture::{blur, Picture};
use super::{signs, FolderLook};

/// The back: a body and the tab at its upper left, melted together where the tab ends.
struct Back {
    body: Rounded,
    tab: Rounded,
    melt: f32,
}

impl Back {
    fn edge(&self, x: f32, y: f32) -> Edge {
        let (body, tab) = (self.body.edge(x, y), self.tab.edge(x, y));
        // Only around the tab's right end: at the left both share one straight side.
        let end = self.tab.left + self.tab.width;
        let melt = self.melt * smooth(end - 2.0 * self.melt, end - 0.5 * self.melt, x);
        let nearer = if body.distance < tab.distance { body } else { tab };
        let overlap = (melt - (body.distance - tab.distance).abs()).max(0.0);
        if overlap <= 0.0 {
            return nearer;
        }
        Edge { distance: nearer.distance - overlap * overlap / (4.0 * melt), out: nearer.out }
    }
}

pub fn draw(look: &FolderLook, size: usize) -> Picture {
    let mut canvas = Picture::new(size);
    let s = size as f32;
    // Straight sides on whole pixels: they stay crisp in every size.
    let at = |share: f32| (s * share).round();
    let margin = if size < 24 { 0.0 } else { at(0.047).max(1.0) };
    let (left, width) = (margin, s - 2.0 * margin);
    let (top, shoulder, fold, bottom) = (at(0.15), at(0.245), at(0.345).max(at(0.245) + 1.0), at(0.865));

    let tint = color(&look.color);
    let glass = Glass { style: look.style, tint, strength: 0.85 };
    let back = Back { body: Rounded::new(left, shoulder, width, bottom - shoulder, 0.15), tab: Rounded::new(left, top, width * 0.42, shoulder - top + s * 0.14, 0.34), melt: s * 0.055 };
    let frame = Rounded::new(left, top, width, bottom - top, 0.15);
    let shadow = if size < 24 { 0.0 } else { glass.shadow() };
    let covered = paint(&mut canvas, &glass, &frame, |x, y| back.edge(x, y), shadow);
    // The back lies in the shade of the front.
    for (spot, cover) in covered.iter().enumerate() {
        canvas.over(spot, [0.0; 3], if look.style == Style::Milk { 0.10 } else { 0.20 } * cover);
    }

    if size >= 32 {
        let sheet = Rounded::new(left + at(0.062), shoulder + at(0.043), width - 2.0 * at(0.062), at(0.30), 0.14);
        let paper = mix([1.0; 3], tint.unwrap_or([1.0; 3]), 0.14);
        let strength = if look.style.bright() { 0.80 } else { 0.62 };
        for spot in 0..size * size {
            let (x, y) = ((spot % size) as f32 + 0.5, (spot / size) as f32 + 0.5);
            let inside = (0.5 - sheet.edge(x, y).distance).clamp(0.0, 1.0);
            canvas.over(spot, paper, strength * inside);
        }
    }

    // What shows through the front is the back and the paper, blurred: that makes it glass.
    let front = Rounded::new(left, fold, width, bottom - fold, 0.20);
    soften(&mut canvas, &front, s * 0.035);
    paint(&mut canvas, &glass, &front, |x, y| front.edge(x, y), shadow * 0.6);

    if size >= 20 {
        if let Some(lines) = look.sign.as_deref().and_then(signs::lines) {
            sign(&mut canvas, &lines, look.style, tint.unwrap_or([0.6; 3]), &front);
        }
    }
    canvas
}

/// Blurs what lies in a shape, and takes the edge of it along so nothing dark creeps in.
fn soften(canvas: &mut Picture, shape: &Rounded, radius: f32) {
    let size = canvas.size;
    let mut blurred = canvas.clone();
    for channel in 0..4 {
        let mut plane: Vec<f32> = canvas.pixels.iter().map(|px| px[channel]).collect();
        blur(&mut plane, size, radius);
        blurred.pixels.iter_mut().zip(plane).for_each(|(px, value)| px[channel] = value);
    }
    for spot in 0..size * size {
        let (x, y) = ((spot % size) as f32 + 0.5, (spot / size) as f32 + 0.5);
        let inside = (0.5 - shape.edge(x, y).distance).clamp(0.0, 1.0);
        for channel in 0..4 {
            let (old, new) = (canvas.pixels[spot][channel], blurred.pixels[spot][channel]);
            canvas.pixels[spot][channel] = old + (new - old) * inside;
        }
    }
}

/// The sign in the middle of the front, with a soft shadow under it.
fn sign(canvas: &mut Picture, lines: &[Vec<(f32, f32)>], style: Style, tint: [f32; 3], front: &Rounded) {
    let size = canvas.size;
    let s = size as f32;
    // Small folders need a larger and stronger sign to be told apart.
    let small = 1.0 - smooth(24.0, 64.0, s);
    let scale = s * (0.33 + 0.10 * small) / 24.0;
    let pen = (scale * 1.0).max(0.62 + 0.14 * small);
    let (x0, y0) = (front.left + front.width / 2.0 - 12.0 * scale, front.top + front.height / 2.0 - 12.0 * scale);
    let place = |(x, y): (f32, f32)| (x0 + x * scale, y0 + y * scale);
    let pieces: Vec<((f32, f32), (f32, f32))> = lines.iter().flat_map(|line| line.windows(2).map(|pair| (place(pair[0]), place(pair[1])))).collect();
    let mut drawn = vec![0.0f32; size * size];
    for (spot, ink) in drawn.iter_mut().enumerate() {
        let (x, y) = ((spot % size) as f32 + 0.5, (spot / size) as f32 + 0.5);
        if x < x0 - 2.0 || y < y0 - 2.0 || x > x0 + 24.0 * scale + 2.0 || y > y0 + 24.0 * scale + 2.0 {
            continue;
        }
        let nearest = pieces.iter().map(|(a, b)| from_line((x, y), *a, *b)).fold(f32::MAX, f32::min);
        *ink = (pen + 0.5 - nearest).clamp(0.0, 1.0);
    }
    let bright = style.bright();
    if size >= 32 {
        let drop = ((s * 0.012).round() as usize).max(1);
        let mut below = vec![0.0f32; size * size];
        below[drop * size..].copy_from_slice(&drawn[..(size - drop) * size]);
        blur(&mut below, size, s * 0.014);
        let (color, strength) = if bright { ([1.0; 3], 0.5) } else { ([0.0; 3], 0.5) };
        below.iter().enumerate().for_each(|(spot, dark)| canvas.over(spot, color, dark * strength));
    }
    let ink = if bright { at_brightness(tint, luminance(tint).min(0.20)) } else { mix([1.0; 3], tint, 0.08) };
    drawn.iter().enumerate().filter(|(_, part)| **part > 0.0).for_each(|(spot, part)| canvas.over(spot, ink, part * 0.96));
}

/// How far a point is from a straight piece.
fn from_line(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (along, to) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
    let length = along.0 * along.0 + along.1 * along.1;
    let share = if length > 0.0 { ((to.0 * along.0 + to.1 * along.1) / length).clamp(0.0, 1.0) } else { 0.0 };
    (to.0 - along.0 * share).hypot(to.1 - along.1 * share)
}

#[cfg(test)]
mod tests {
    use super::super::super::icons::picture::ICON_SIZES;
    use super::*;

    #[test]
    fn draws_every_folder_in_every_size() {
        for style in Style::ALL {
            for size in ICON_SIZES {
                let look = FolderLook { style, color: "#ff7a3d".into(), sign: None };
                let plain = draw(&look, size);
                assert!(plain.pixels.iter().flatten().all(|c| c.is_finite() && (-0.001..=1.001).contains(c)), "{style:?} {size}");
                // Solid in the middle, free above the body at the right, where no tab is.
                assert!(plain.pixels[size * 6 / 10 * size + size / 2][3] > 0.4, "{style:?} {size}");
                assert!(plain.pixels[size / 8 * size + size * 8 / 10][3] < 0.3, "{style:?} {size}");
                let signed = draw(&FolderLook { sign: Some("heart".into()), ..look }, size);
                assert_eq!(signed == plain, size < 20, "{style:?} {size}");
            }
        }
    }

    #[test]
    fn the_tab_melts_into_the_body() {
        let back = Back { body: Rounded::new(10.0, 60.0, 230.0, 150.0, 0.15), tab: Rounded::new(10.0, 38.0, 96.0, 58.0, 0.34), melt: 14.0 };
        // The inner corner is filled a little, the left side stays straight.
        assert!(back.edge(108.0, 57.5).distance < back.body.edge(108.0, 57.5).distance.min(back.tab.edge(108.0, 57.5).distance));
        assert!((back.edge(10.0, 90.0).distance).abs() < 0.01);
        assert!(back.edge(180.0, 50.0).distance > 5.0);
    }
}
