//! Small square pictures with transparency: what a tile is drawn on and what a logo comes as.
//! Colors are kept multiplied with their opacity, from 0 to 1, so scaling and laying one over
//! another never leaves dark seams.

pub type Pixel = [f32; 4];

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub size: usize,
    pub pixels: Vec<Pixel>,
}

/// The sizes an icon file carries: Windows' own steps from 100 to 250 %, and the largest view.
pub const ICON_SIZES: [usize; 11] = [16, 20, 24, 32, 40, 48, 64, 72, 96, 128, 256];

impl Picture {
    pub fn new(size: usize) -> Self {
        Self { size, pixels: vec![[0.0; 4]; size * size] }
    }

    /// From plain RGBA bytes; anything but a square is put in the middle of one.
    pub fn from_rgba(width: usize, height: usize, rgba: &[u8]) -> Self {
        let size = width.max(height);
        let mut picture = Self::new(size);
        let (left, top) = ((size - width) / 2, (size - height) / 2);
        for (at, px) in rgba.as_chunks::<4>().0.iter().enumerate().take(width * height) {
            let alpha = f32::from(px[3]) / 255.0;
            let color = |c: u8| f32::from(c) / 255.0 * alpha;
            picture.pixels[(top + at / width) * size + left + at % width] = [color(px[0]), color(px[1]), color(px[2]), alpha];
        }
        picture
    }

    /// Plain RGBA bytes. A trace of noise keeps soft gradients from showing steps.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for (at, px) in self.pixels.iter().enumerate() {
            let alpha = px[3].clamp(0.0, 1.0);
            if alpha < 0.002 {
                out.extend_from_slice(&[0; 4]);
                continue;
            }
            let noise = (((at as u32).wrapping_mul(2_654_435_761) >> 16) as f32 / 65_536.0 - 0.5) * 0.9;
            let byte = |c: f32| (c.clamp(0.0, alpha) / alpha * 255.0 + noise).round().clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[byte(px[0]), byte(px[1]), byte(px[2]), (alpha * 255.0).round() as u8]);
        }
        out
    }

    /// Reads a picture back that `png` wrote.
    pub fn from_png(bytes: &[u8]) -> Option<Self> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
        let (width, height) = (reader.info().width as usize, reader.info().height as usize);
        if (reader.info().color_type, reader.info().bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) || width.max(height) > 1024 {
            return None;
        }
        let mut rgba = vec![0; reader.output_buffer_size()?];
        reader.next_frame(&mut rgba).ok()?;
        Some(Self::from_rgba(width, height, &rgba))
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        crate::shell::encode_png(self.size as u32, self.size as u32, &self.to_rgba())
    }

    /// Lays `color` (not multiplied) over a pixel.
    pub fn over(&mut self, at: usize, color: [f32; 3], alpha: f32) {
        let alpha = alpha.clamp(0.0, 1.0);
        let below = &mut self.pixels[at];
        for (channel, c) in below.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
            *channel = c * alpha + *channel * (1.0 - alpha);
        }
    }

    /// Lays a finished pixel over another, weakened to `amount`.
    pub fn over_pixel(&mut self, at: usize, px: Pixel, amount: f32) {
        let keep = 1.0 - px[3] * amount;
        for (channel, c) in self.pixels[at].iter_mut().zip(px) {
            *channel = c * amount + *channel * keep;
        }
    }

    /// The smallest square around everything visible: icons that Windows has only small come
    /// as a little picture in a large empty frame.
    pub fn trimmed(&self) -> Self {
        let seen = |at: &usize| self.pixels[*at].get(3).is_some_and(|alpha| *alpha > 0.05);
        let (mut left, mut top, mut right, mut bottom) = (self.size, self.size, 0, 0);
        for at in (0..self.pixels.len()).filter(seen) {
            let (x, y) = (at % self.size, at / self.size);
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
        }
        if left >= right {
            return self.clone();
        }
        let side = (right - left).max(bottom - top);
        let mut cut = Self::new(side);
        let (x0, y0) = ((side - (right - left)) / 2, (side - (bottom - top)) / 2);
        for y in top..bottom {
            let from = y * self.size;
            let to = (y0 + y - top) * side + x0;
            cut.pixels[to..to + right - left].copy_from_slice(&self.pixels[from + left..from + right]);
        }
        cut
    }

    /// The same picture in another size, sharp: a smooth curve when it grows, a wide one that
    /// looks at every pixel when it shrinks.
    pub fn scaled(&self, size: usize) -> Self {
        if size == self.size || size == 0 || self.size == 0 {
            return self.clone();
        }
        let weights = weights(self.size, size);
        // Rows first, then columns.
        let mut rows = vec![[0.0f32; 4]; size * self.size];
        for y in 0..self.size {
            let line = &self.pixels[y * self.size..(y + 1) * self.size];
            for (x, (from, curve)) in weights.iter().enumerate() {
                rows[y * size + x] = blend(curve.iter().zip(&line[*from..]).map(|(w, px)| (*w, *px)));
            }
        }
        let mut out = Self::new(size);
        for (y, (from, curve)) in weights.iter().enumerate() {
            for x in 0..size {
                let mut px = blend(curve.iter().enumerate().map(|(i, w)| (*w, rows[(from + i) * size + x])));
                px[3] = px[3].clamp(0.0, 1.0);
                (0..3).for_each(|c| px[c] = px[c].clamp(0.0, px[3]));
                out.pixels[y * size + x] = px;
            }
        }
        out
    }
}

fn blend(parts: impl Iterator<Item = (f32, Pixel)>) -> Pixel {
    let mut sum = [0.0; 4];
    for (weight, px) in parts {
        (0..4).for_each(|c| sum[c] += px[c] * weight);
    }
    sum
}

/// For every new pixel: the first old one it looks at, and how much each counts.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f32 / to as f32;
    let shrinking = step > 1.0;
    let reach = if shrinking { 3.0 * step } else { 2.0 };
    let curve = |distance: f32| if shrinking { lanczos(distance / step) } else { cubic(distance) };
    (0..to)
        .map(|at| {
            let middle = (at as f32 + 0.5) * step;
            let first = (middle - reach).floor().max(0.0) as usize;
            let last = ((middle + reach).ceil() as usize).min(from);
            let mut list: Vec<f32> = (first..last).map(|i| curve(i as f32 + 0.5 - middle)).collect();
            let sum: f32 = list.iter().sum();
            list.iter_mut().for_each(|w| *w /= sum);
            (first, list)
        })
        .collect()
}

fn lanczos(x: f32) -> f32 {
    use std::f32::consts::PI;
    match x.abs() {
        x if x < 1e-4 => 1.0,
        x if x < 3.0 => 3.0 * (PI * x).sin() * (PI * x / 3.0).sin() / (PI * PI * x * x),
        _ => 0.0,
    }
}

fn cubic(x: f32) -> f32 {
    match x.abs() {
        x if x < 1.0 => 1.5 * x * x * x - 2.5 * x * x + 1.0,
        x if x < 2.0 => -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0,
        _ => 0.0,
    }
}

/// Softens a plane of values; three quick passes look like one real blur.
pub fn blur(plane: &mut [f32], size: usize, radius: f32) {
    let reach = (radius.round() as usize).max(1);
    let mut line = vec![0.0f32; size];
    for _ in 0..3 {
        for (start, step) in (0..size).map(|y| (y * size, 1)).chain((0..size).map(|x| (x, size))) {
            let mut sum: f32 = (0..reach.min(size)).map(|i| plane[start + i * step]).sum();
            for i in 0..size {
                if i + reach < size {
                    sum += plane[start + (i + reach) * step];
                }
                line[i] = sum / (2 * reach + 1) as f32;
                if i >= reach {
                    sum -= plane[start + (i - reach) * step];
                }
            }
            (0..size).for_each(|i| plane[start + i * step] = line[i]);
        }
    }
}

fn directory(sizes: &[usize], pictures: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    [0u16, 1, sizes.len() as u16].iter().for_each(|word| out.extend_from_slice(&word.to_le_bytes()));
    let mut at = 6 + 16 * sizes.len();
    for (size, picture) in sizes.iter().zip(pictures) {
        // 256 doesn't fit a byte; the format writes it as 0.
        let side = (size % 256) as u8;
        out.extend_from_slice(&[side, side, 0, 0, 1, 0, 32, 0]);
        out.extend_from_slice(&(picture.len() as u32).to_le_bytes());
        out.extend_from_slice(&(at as u32).to_le_bytes());
        at += picture.len();
    }
    pictures.iter().for_each(|picture| out.extend_from_slice(picture));
    out
}

/// One picture the old way: 32 bits per pixel from the bottom up, then one bit per pixel that
/// says "see-through" to whatever doesn't know about opacity.
fn bitmap(size: usize, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + size * size * 4 + size * size / 8 + size * 4);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&(2 * size as i32).to_le_bytes());
    out.extend_from_slice(&[1, 0, 32, 0]);
    out.extend_from_slice(&[0; 24]);
    let rows = || rgba.chunks_exact(size * 4).rev();
    for px in rows().flat_map(|row| row.as_chunks::<4>().0) {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    for row in rows() {
        let mut bits = vec![0u8; size.div_ceil(32) * 4];
        for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
            if px[3] == 0 {
                bits[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&bits);
    }
    out
}

/// An icon file with every size Windows asks for, each one drawn for its size.
pub fn icon_file(draw: impl Fn(usize) -> Picture) -> Result<Vec<u8>, String> {
    let pictures = ICON_SIZES
        .iter()
        .map(|size| {
            let picture = draw(*size);
            if *size == 256 { picture.png() } else { Ok(bitmap(*size, &picture.to_rgba())) }
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(directory(&ICON_SIZES, &pictures))
}

/// An icon nobody sees, in every size, for the place of the shortcut arrow.
///
/// Tried on build 26200 (2026-12-16, in a process of its own): a picture that is empty through
/// and through gives black squares over every icon, because Windows takes "no opacity anywhere"
/// for "opaque". One pixel of the faintest opacity and a see-through mask prevent that.
pub fn empty_icon_file() -> Vec<u8> {
    let pictures: Vec<Vec<u8>> = ICON_SIZES
        .iter()
        .map(|size| {
            let mut picture = bitmap(*size, &vec![0; size * size * 4]);
            picture[40 + 3] = 1;
            picture
        })
        .collect();
    directory(&ICON_SIZES, &pictures)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(size: usize) -> Picture {
        let mut picture = Picture::new(size);
        for at in 0..size * size {
            let (x, y) = ((at % size) as f32 - size as f32 / 2.0, (at / size) as f32 - size as f32 / 2.0);
            if x * x + y * y < (size * size) as f32 / 9.0 {
                picture.over(at, [1.0, 0.5, 0.0], 1.0);
            }
        }
        picture
    }

    #[test]
    fn bytes_come_back_as_they_went_in() {
        let rgba = [255, 0, 0, 255, 0, 128, 255, 128, 0, 0, 0, 0, 10, 200, 30, 255];
        let back = Picture::from_rgba(2, 2, &rgba).to_rgba();
        assert!(rgba.iter().zip(&back).all(|(a, b)| a.abs_diff(*b) <= 1), "{back:?}");
        let picture = Picture::from_rgba(2, 2, &rgba);
        assert_eq!(Picture::from_png(&picture.png().unwrap()).unwrap().size, 2);
        assert_eq!(Picture::from_png(b"kein Bild"), None);
        // Not square: in the middle, with room above and below.
        let wide = Picture::from_rgba(4, 2, &[255; 32]);
        assert_eq!((wide.size, wide.pixels[0][3], wide.pixels[4][3], wide.pixels[15][3]), (4, 0.0, 1.0, 0.0));
    }

    #[test]
    fn scaling_keeps_color_and_weight() {
        for (from, to) in [(256, 28), (48, 148), (100, 100), (32, 31)] {
            let (before, after) = (dot(from), dot(from).scaled(to));
            let share = |p: &Picture| p.pixels.iter().map(|px| px[3]).sum::<f32>() / (p.size * p.size) as f32;
            assert!((share(&before) - share(&after)).abs() < 0.02, "{from} to {to}");
            let middle = after.pixels[to / 2 * to + to / 2];
            assert!((middle[0] - 1.0).abs() < 0.02 && (middle[1] - 0.5).abs() < 0.02 && middle[2] < 0.02, "{middle:?}");
        }
    }

    #[test]
    fn a_small_icon_in_a_large_frame_is_cut_out() {
        let mut frame = Picture::new(256);
        for (x, y) in (0..48).flat_map(|y| (0..40).map(move |x| (x, y))) {
            frame.over(y * 256 + x, [0.2, 0.4, 0.6], 1.0);
        }
        let cut = frame.trimmed();
        assert_eq!(cut.size, 48);
        assert_eq!((cut.pixels[0][3], cut.pixels[24 * 48 + 24][3], cut.pixels[47][3]), (0.0, 1.0, 0.0));
        assert_eq!(Picture::new(8).trimmed().size, 8);
    }

    #[test]
    fn an_icon_file_holds_every_size_once() {
        let file = icon_file(dot).unwrap();
        assert_eq!(&file[..6], [0, 0, 1, 0, ICON_SIZES.len() as u8, 0]);
        let mut end = 6 + 16 * ICON_SIZES.len();
        for (i, size) in ICON_SIZES.iter().enumerate() {
            let entry = &file[6 + 16 * i..22 + 16 * i];
            assert_eq!(usize::from(entry[0]), size % 256);
            let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
            let at = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            assert_eq!(at, end);
            end += len;
            if *size == 256 {
                assert_eq!(&file[at..at + 4], b"\x89PNG");
            } else {
                assert_eq!(len, 40 + size * size * 4 + size * size.div_ceil(32) * 4);
            }
        }
        assert_eq!(file.len(), end);
    }

    #[test]
    fn the_empty_icon_is_not_empty_through_and_through() {
        let file = empty_icon_file();
        for (i, size) in ICON_SIZES.iter().enumerate() {
            let at = u32::from_le_bytes(file[18 + 16 * i..22 + 16 * i].try_into().unwrap()) as usize;
            let colors = &file[at + 40..at + 40 + size * size * 4];
            assert_eq!(colors.iter().filter(|byte| **byte != 0).count(), 1);
            assert_eq!(colors[3], 1);
            // The mask says "see-through" for every pixel.
            let row = &file[at + 40 + size * size * 4..][..size / 8];
            assert!(row.iter().all(|bits| *bits == 0xFF), "{size}");
        }
    }
}
