//! Looking at what was drawn: did the stroke arrive, where can paint be poured without running
//! out, what is still uncovered. All on the canvas as it is on the screen.

pub type Rgb = [u8; 3];
pub type Spot = (i32, i32);

/// A piece of the screen: `left`, `top` are screen pixels.
#[derive(Clone)]
pub struct Picture {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

/// How far two colours are apart, 0 to 441.
pub fn apart(a: Rgb, b: Rgb) -> f64 {
    let d = |i: usize| f64::from(a[i]) - f64::from(b[i]);
    (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt()
}

/// Still the same colour for a paint bucket (screens blend a little where the canvas is zoomed).
const SAME: f64 = 14.0;
/// This close it counts as the colour that was wanted.
const WANTED: f64 = 48.0;

impl Picture {
    pub fn at(&self, spot: Spot) -> Option<Rgb> {
        let (x, y) = (spot.0 - self.left, spot.1 - self.top);
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        Some([self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]])
    }

    /// Small enough to keep, exact enough to tell whether something changed.
    pub fn small(&self) -> Picture {
        let (rgba, width, height) = crate::capture::downscale(&self.rgba, self.width.max(0) as u32, self.height.max(0) as u32, 240);
        Picture { left: 0, top: 0, width: width as i32, height: height as i32, rgba }
    }

    /// Nothing worth mentioning differs (a hair of zoom blending does).
    pub fn same_as(&self, other: &Picture) -> bool {
        (self.width, self.height) == (other.width, other.height) && self.differing(other) <= 3
    }

    /// Nothing at all differs. On a small picture an eye or a button is only a pixel or two, and
    /// pale ones: `same_as` doesn't see whether they are there.
    pub fn exactly(&self, other: &Picture) -> bool {
        (self.width, self.height) == (other.width, other.height) && self.beyond(other, 5) == 0
    }

    /// Pixels that differ.
    pub fn differing(&self, other: &Picture) -> usize {
        self.beyond(other, 20)
    }

    fn beyond(&self, other: &Picture, by: u8) -> usize {
        self.rgba.chunks_exact(4).zip(other.rgba.chunks_exact(4)).filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(a, b)| a.abs_diff(*b) > by)).count()
    }

    /// The one colour of the whole picture, if it has only one. Its rim doesn't count: the canvas'
    /// frame lies there, or its shadow.
    pub fn blank(&self) -> Option<Rgb> {
        let rim = if self.width.min(self.height) > 24 { 4 } else { 0 };
        let first = self.at((self.left + rim, self.top + rim))?;
        (rim..self.height - rim).all(|y| (rim..self.width - rim).all(|x| self.at((self.left + x, self.top + y)).is_some_and(|c| apart(c, first) < SAME))).then_some(first)
    }
}

/// The share of `path` where the stroke is: the wanted colour where it is known, else any change.
/// Beside the exact pixel counts too: a thin line lies between two.
pub fn arrived(path: &[Spot], colour: Option<Rgb>, before: &Picture, now: &Picture) -> f64 {
    let (mut hit, mut all) = (0, 0);
    for spot in along(path, 5.0) {
        let (Some(was), Some(_)) = (before.at(spot), now.at(spot)) else { continue };
        all += 1;
        let near = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];
        let mut seen = near.iter().filter_map(|(dx, dy)| now.at((spot.0 + dx, spot.1 + dy)));
        hit += usize::from(match colour {
            // Yellow on white: close to yellow, and closer than the white was.
            Some(wanted) => seen.any(|c| apart(c, wanted) < WANTED.min((apart(was, wanted) * 0.6).max(SAME))),
            None => seen.any(|c| apart(c, was) > 24.0),
        });
    }
    if all == 0 { 1.0 } else { f64::from(hit as u32) / f64::from(all as u32) }
}

/// Points every `step` pixels along a path, its corners included.
pub fn along(path: &[Spot], step: f64) -> Vec<Spot> {
    let mut out: Vec<Spot> = path.first().copied().into_iter().collect();
    for pair in path.windows(2) {
        let (dx, dy) = (f64::from(pair[1].0 - pair[0].0), f64::from(pair[1].1 - pair[0].1));
        let count = (dx.hypot(dy) / step).ceil().max(1.0) as i32;
        for i in 1..=count {
            let t = f64::from(i) / f64::from(count);
            out.push((pair[0].0 + (dx * t).round() as i32, pair[0].1 + (dy * t).round() as i32));
        }
    }
    out
}

/// The inside of a closed outline, with some room around it.
pub struct Area {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    inside: Vec<bool>,
}

/// So much further in than the rim the search for hairs begins.
pub const INSET: i32 = 4;

/// Room around the outline in which paint that runs out is noticed.
const AROUND: i32 = 14;

impl Area {
    /// What lies at least `rim` pixels inside of `ring`.
    pub fn within(ring: &[Spot], rim: i32) -> Area {
        let (left, right) = (ring.iter().map(|p| p.0).min().unwrap_or(0) - AROUND, ring.iter().map(|p| p.0).max().unwrap_or(0) + AROUND);
        let (top, bottom) = (ring.iter().map(|p| p.1).min().unwrap_or(0) - AROUND, ring.iter().map(|p| p.1).max().unwrap_or(0) + AROUND);
        let (width, height) = (right - left + 1, bottom - top + 1);
        let mut inside = vec![false; (width * height) as usize];
        for y in 0..height {
            for (from, to) in crossings(ring, f64::from(top + y) + 0.01).chunks_exact(2).map(|pair| (pair[0], pair[1])) {
                for x in (from.ceil() as i32 - left).max(0)..=(to.floor() as i32 - left).min(width - 1) {
                    inside[(y * width + x) as usize] = true;
                }
            }
        }
        let mut area = Area { left, top, width, height, inside };
        for _ in 0..rim {
            area.shrink();
        }
        area
    }

    /// One pixel off all around.
    fn shrink(&mut self) {
        let before = self.inside.clone();
        let w = self.width as usize;
        for i in 0..before.len() {
            let (x, y) = (i % w, i / w);
            self.inside[i] = before[i] && x > 0 && x + 1 < w && y > 0 && y + 1 < self.height as usize && before[i - 1] && before[i + 1] && before[i - w] && before[i + w];
        }
    }

    fn has(&self, spot: Spot) -> bool {
        let (x, y) = (spot.0 - self.left, spot.1 - self.top);
        x >= 0 && y >= 0 && x < self.width && y < self.height && self.inside[(y * self.width + x) as usize]
    }

    pub fn size(&self) -> usize {
        self.inside.iter().filter(|inside| **inside).count()
    }

    fn spot(&self, i: usize) -> Spot {
        (self.left + (i as i32) % self.width, self.top + (i as i32) / self.width)
    }

    /// How much of it has that colour.
    pub fn covered(&self, picture: &Picture, colour: Rgb) -> f64 {
        let (mut hit, mut all) = (0u32, 0u32);
        for i in (0..self.inside.len()).filter(|i| self.inside[*i]) {
            let Some(seen) = picture.at(self.spot(i)) else { continue };
            all += 1;
            hit += u32::from(apart(seen, colour) < WANTED);
        }
        if all == 0 { 1.0 } else { f64::from(hit) / f64::from(all) }
    }

    /// How much of it changed at all (a pen whose colour NOVA doesn't know).
    pub fn changed(&self, before: &Picture, now: &Picture) -> f64 {
        let (mut hit, mut all) = (0u32, 0u32);
        for i in (0..self.inside.len()).filter(|i| self.inside[*i]) {
            let (Some(was), Some(is)) = (before.at(self.spot(i)), now.at(self.spot(i))) else { continue };
            all += 1;
            hit += u32::from(apart(was, is) > 24.0);
        }
        if all == 0 { 1.0 } else { f64::from(hit) / f64::from(all) }
    }

    /// The biggest piece of one colour in there that isn't `colour` yet: where to pour, and
    /// whether the paint would stay inside. None: nothing worth it left.
    pub fn next_pour(&self, picture: &Picture, colour: Rgb, smallest: usize) -> Option<Pour> {
        let mut seen = vec![false; self.inside.len()];
        let mut best: Option<Vec<usize>> = None;
        let mut best_safe = true;
        for start in 0..self.inside.len() {
            if seen[start] || !self.inside[start] {
                continue;
            }
            let Some(seed) = picture.at(self.spot(start)) else {
                seen[start] = true;
                continue;
            };
            if apart(seed, colour) < SAME {
                seen[start] = true;
                continue;
            }
            // As a paint bucket goes: over everything of that colour, wherever it leads.
            let (mut piece, mut safe) = (vec![start], true);
            seen[start] = true;
            let mut next = 0;
            while next < piece.len() {
                let i = piece[next];
                next += 1;
                let (x, y) = ((i as i32) % self.width, (i as i32) / self.width);
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= self.width || ny >= self.height {
                        // Out of the room around the shape: it runs out. (Over the canvas' edge it can't.)
                        safe &= picture.at((self.left + nx, self.top + ny)).is_none();
                        continue;
                    }
                    let n = (ny * self.width + nx) as usize;
                    if !seen[n] && picture.at(self.spot(n)).is_some_and(|c| apart(c, seed) < SAME) {
                        seen[n] = true;
                        piece.push(n);
                    }
                }
            }
            piece.retain(|i| self.inside[*i]);
            if best.as_ref().is_none_or(|known| piece.len() > known.len()) {
                (best, best_safe) = (Some(piece), safe);
            }
        }
        let piece = best.filter(|piece| piece.len() >= smallest)?;
        Some(Pour { at: self.deepest(&piece), size: piece.len(), safe: best_safe })
    }

    /// The pixel of a piece that is farthest from its edge.
    fn deepest(&self, piece: &[usize]) -> Spot {
        let w = self.width as usize;
        let mut deep = vec![0u16; self.inside.len()];
        for i in piece {
            deep[*i] = u16::MAX;
        }
        let edge = |i: usize| i % w == 0 || i % w == w - 1 || i < w || i + w >= self.inside.len();
        let mut sorted = piece.to_vec();
        sorted.sort_unstable();
        for i in &sorted {
            deep[*i] = if edge(*i) { 1 } else { deep[*i].min(deep[i - 1].min(deep[i - w]).saturating_add(1)) };
        }
        for i in sorted.iter().rev() {
            if !edge(*i) {
                deep[*i] = deep[*i].min(deep[i + 1].min(deep[i + w]).saturating_add(1));
            }
        }
        self.spot(sorted.into_iter().max_by_key(|i| deep[*i]).unwrap_or(0))
    }
}

/// Where to pour paint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pour {
    pub at: Spot,
    pub size: usize,
    /// It stays inside the shape.
    pub safe: bool,
}

/// Where a line at height `y` goes in and out of a closed outline, from left to right.
fn crossings(ring: &[Spot], y: f64) -> Vec<f64> {
    let mut out = Vec::new();
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (ay, by) = (f64::from(a.1), f64::from(b.1));
        if (ay <= y) != (by <= y) {
            out.push(f64::from(a.0) + (y - ay) / (by - ay) * f64::from(b.0 - a.0));
        }
    }
    out.sort_by(f64::total_cmp);
    if out.len() % 2 == 1 {
        out.pop();
    }
    out
}

/// What shows through after pouring: the soft edges of what lay there before, a hair wide and too
/// thin for the bucket. A stroke along each, and how thick.
/// `whole`: nothing goes beyond it. `area` is a little smaller: along the rim there are always some.
/// Second: what is more than a hair, an old outline for example, as left, top, right, bottom.
#[allow(clippy::type_complexity)]
pub fn hairs(whole: &Area, area: &Area, picture: &Picture, colour: Rgb) -> (Vec<(Vec<Spot>, f64)>, Vec<(i32, i32, i32, i32)>) {
    /// Pieces of a dashed hair this near belong together.
    const CELL: i32 = 7;
    const MOST: usize = 14;
    let along_path = |path: &[Spot]| along(path, 3.0).into_iter();
    let (columns, rows) = (area.width / CELL + 1, area.height / CELL + 1);
    // For each cell: how many bare pixels, the sums of x and y, and how far they reach.
    let mut cells = vec![(0i64, 0i64, 0i64, [i32::MAX, i32::MIN, i32::MAX, i32::MIN]); (columns * rows) as usize];
    for i in (0..area.inside.len()).filter(|i| area.inside[*i]) {
        let spot = area.spot(i);
        if picture.at(spot).is_some_and(|c| apart(c, colour) >= SAME) {
            let (x, y) = (spot.0 - area.left, spot.1 - area.top);
            let cell = &mut cells[(y / CELL * columns + x / CELL) as usize];
            (cell.0, cell.1, cell.2) = (cell.0 + 1, cell.1 + i64::from(spot.0), cell.2 + i64::from(spot.1));
            cell.3 = [cell.3[0].min(spot.0), cell.3[1].max(spot.0), cell.3[2].min(spot.1), cell.3[3].max(spot.1)];
        }
    }
    let mut found: Vec<(i64, Option<(Vec<Spot>, f64)>, (i32, i32, i32, i32))> = Vec::new();
    let mut done = vec![false; cells.len()];
    for start in 0..cells.len() {
        if done[start] || cells[start].0 == 0 {
            continue;
        }
        let mut piece = vec![start];
        done[start] = true;
        let mut next = 0;
        while next < piece.len() {
            let (x, y) = ((piece[next] as i32) % columns, (piece[next] as i32) / columns);
            next += 1;
            for (dx, dy) in (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy))) {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < columns && ny < rows {
                    let n = (ny * columns + nx) as usize;
                    if !done[n] && cells[n].0 > 0 {
                        done[n] = true;
                        piece.push(n);
                    }
                }
            }
        }
        // Along its longer side, through the middle of what is bare there.
        let span = |of: &dyn Fn(i32) -> i32| piece.iter().map(|i| of(*i as i32)).max().unwrap_or(0) - piece.iter().map(|i| of(*i as i32)).min().unwrap_or(0);
        let lies = span(&|i| i % columns) >= span(&|i| i / columns);
        let mut groups: std::collections::BTreeMap<i32, Vec<usize>> = std::collections::BTreeMap::new();
        for i in &piece {
            groups.entry(if lies { *i as i32 % columns } else { *i as i32 / columns }).or_default().push(*i);
        }
        let mut path: Vec<Spot> = Vec::new();
        let mut thick = 0;
        let mut ends = [i32::MAX, i32::MIN, i32::MAX, i32::MIN];
        for group in groups.values() {
            let (count, x, y) = group.iter().fold((0, 0, 0), |sum, i| (sum.0 + cells[*i].0, sum.1 + cells[*i].1, sum.2 + cells[*i].2));
            path.push(((x / count) as i32, (y / count) as i32));
            let reach = group.iter().fold([i32::MAX, i32::MIN, i32::MAX, i32::MIN], |r, i| [r[0].min(cells[*i].3[0]), r[1].max(cells[*i].3[1]), r[2].min(cells[*i].3[2]), r[3].max(cells[*i].3[3])]);
            thick = thick.max(if lies { reach[3] - reach[2] } else { reach[1] - reach[0] });
            ends = [ends[0].min(reach[0]), ends[1].max(reach[1]), ends[2].min(reach[2]), ends[3].max(reach[3])];
        }
        let last = path.len() - 1;
        let patch = (ends[0], ends[2], ends[1], ends[3]);
        let bare: i64 = piece.iter().map(|i| cells[*i].0).sum();
        // Up to the rim, where it was left out.
        if lies {
            (path[0].0, path[last].0) = (ends[0] - INSET, ends[1] + INSET);
        } else {
            (path[0].1, path[last].1) = (ends[2] - INSET, ends[3] + INSET);
        }
        // A few pixels nobody sees.
        if bare < 8 {
            continue;
        }
        let mut hair = None;
        // Not a hair but a patch: that is for the pen that fills.
        if thick <= 16 {
            if path.len() == 1 {
                path.push((path[0].0 + 1, path[0].1));
            }
            if along_path(&path).all(|spot| whole.has(spot)) {
                hair = Some((path, f64::from(thick + 4).max(5.0)));
            }
        }
        found.push((bare, hair, patch));
    }
    // What shows most comes first: along a sloping rim there are always some specks.
    found.sort_by_key(|(bare, _, _)| std::cmp::Reverse(*bare));
    found.truncate(MOST);
    let patches = found.iter().filter(|(_, hair, _)| hair.is_none()).map(|(_, _, patch)| *patch).collect();
    (found.into_iter().filter_map(|(_, hair, _)| hair).collect(), patches)
}

/// The part of a closed outline that lies in a box, closed again.
pub fn cut(ring: &[Spot], (left, top, right, bottom): (i32, i32, i32, i32)) -> Vec<Spot> {
    let mut ring = ring.to_vec();
    if ring.first() == ring.last() {
        ring.pop();
    }
    // One side of the box after the other: along x or y, from where on, and which way is in.
    for (across, at, more) in [(true, left, true), (true, right, false), (false, top, true), (false, bottom, false)] {
        let of = |p: Spot| if across { p.0 } else { p.1 };
        let within = |p: Spot| if more { of(p) >= at } else { of(p) <= at };
        let mut kept = Vec::new();
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if within(a) {
                kept.push(a);
            }
            if within(a) != within(b) {
                let t = f64::from(at - of(a)) / f64::from(of(b) - of(a));
                let on = |a: i32, b: i32| a + (f64::from(b - a) * t).round() as i32;
                kept.push(if across { (at, on(a.1, b.1)) } else { (on(a.0, b.0), at) });
            }
        }
        ring = kept;
    }
    ring.extend(ring.first().copied());
    ring
}

/// Short strokes with a pen `pen` pixels wide over what of the area doesn't have the colour yet:
/// the tips and corners a thick pen didn't reach.
pub fn gaps(area: &Area, picture: &Picture, colour: Rgb, pen: f64) -> Vec<Vec<Spot>> {
    const MOST: usize = 60;
    let mut strokes: Vec<Vec<Spot>> = Vec::new();
    for y in (0..area.height).step_by((pen * 0.6).round().max(1.0) as usize) {
        let mut run: Option<(i32, i32)> = None;
        for x in 0..=area.width {
            let spot = (area.left + x, area.top + y);
            let bare = x < area.width && area.inside[(y * area.width + x) as usize] && picture.at(spot).is_some_and(|c| apart(c, colour) >= WANTED * 0.5);
            run = match (run, bare) {
                (Some((from, _)), true) => Some((from, spot.0)),
                (None, true) => Some((spot.0, spot.0)),
                (Some((from, to)), false) => {
                    // A pixel or two is the soft edge of a stroke.
                    if to - from >= 2 && strokes.len() < MOST {
                        strokes.push(vec![(from, spot.1), (to, spot.1)]);
                    }
                    None
                }
                (None, false) => None,
            };
        }
    }
    strokes
}

/// Strokes with a pen `pen` pixels wide that cover the inside of an outline, back and forth and
/// without lifting the pen where it goes on right below.
pub fn hatch(ring: &[Spot], pen: f64) -> Vec<Vec<Spot>> {
    let (top, bottom) = (ring.iter().map(|p| p.1).min().unwrap_or(0), ring.iter().map(|p| p.1).max().unwrap_or(0));
    let half = pen / 2.0;
    let step = (pen * 0.62).max(1.0);
    // Where the round pen fits on a row: the outline a little above and below counts too, or it
    // would run over a sloping side.
    let fits = |row: f64| -> Vec<(f64, f64)> {
        let mut rows: Vec<(f64, f64)> = crossings(ring, row + 0.01).chunks_exact(2).map(|p| (p[0] + half, p[1] - half)).collect();
        for share in [-0.95, -0.6, 0.6, 0.95] {
            let near = crossings(ring, row + share * half + 0.01);
            let reach = half * f64::sqrt(1.0 - share * share);
            rows = rows.into_iter().flat_map(|(from, to)| near.chunks_exact(2).map(move |p| (from.max(p[0] + reach), to.min(p[1] - reach))).collect::<Vec<_>>()).filter(|(from, to)| to >= from).collect();
        }
        rows
    };
    let mut strokes: Vec<Vec<Spot>> = Vec::new();
    // The strokes that ended in the row above: (from, to, which stroke).
    let mut above: Vec<(f64, f64, usize)> = Vec::new();
    let mut y = f64::from(top) + half;
    let mut to_right = true;
    while y <= f64::from(bottom) - half + step * 0.5 {
        let row = y.min(f64::from(bottom) - half).max(f64::from(top));
        let mut here = Vec::new();
        for (from, to) in fits(row) {
            let ends = if to_right { [(from, row), (to, row)] } else { [(to, row), (from, row)] };
            let ends = ends.map(|(x, y)| (x.round() as i32, y.round() as i32));
            // Straight on from the piece above, if that ended right over the start of this one.
            let on = above.iter().position(|(a, b, stroke)| *a <= to && *b >= from && strokes[*stroke].last().is_some_and(|end| f64::from((end.0 - ends[0].0).abs()) <= pen * 1.5));
            match on.map(|at| above.remove(at)) {
                Some((_, _, stroke)) => {
                    strokes[stroke].extend(ends);
                    here.push((from, to, stroke));
                }
                None => {
                    strokes.push(ends.to_vec());
                    here.push((from, to, strokes.len() - 1));
                }
            }
        }
        above = here;
        to_right = !to_right;
        y += step;
    }
    strokes
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgb = [255; 3];
    const RED: Rgb = [237, 28, 36];

    fn sheet(width: i32, height: i32) -> Picture {
        Picture { left: 100, top: 50, width, height, rgba: vec![255; (width * height * 4) as usize] }
    }

    fn dot(picture: &mut Picture, spot: Spot, half: i32, colour: Rgb) {
        for y in -half..=half {
            for x in -half..=half {
                let (px, py) = (spot.0 + x - picture.left, spot.1 + y - picture.top);
                if px >= 0 && py >= 0 && px < picture.width && py < picture.height {
                    let i = ((py * picture.width + px) * 4) as usize;
                    picture.rgba[i..i + 3].copy_from_slice(&colour);
                }
            }
        }
    }

    /// A round brush, as Paint's.
    fn round(picture: &mut Picture, spot: Spot, half: i32) {
        for (x, y) in (-half..=half).flat_map(|y| (-half..=half).map(move |x| (x, y))).filter(|(x, y)| x * x + y * y <= half * half) {
            dot(picture, (spot.0 + x, spot.1 + y), 0, RED);
        }
    }

    fn ring() -> Vec<Spot> {
        vec![(150, 100), (250, 100), (250, 180), (150, 180), (150, 100)]
    }

    #[test]
    fn a_missing_piece_of_a_stroke_is_noticed() {
        let before = sheet(300, 200);
        let mut now = before.clone();
        for spot in along(&ring(), 1.0).into_iter().filter(|p| p.0 < 250) {
            dot(&mut now, spot, 1, RED);
        }
        let share = arrived(&ring(), Some(RED), &before, &now);
        assert!((0.6..0.85).contains(&share), "{share}");
        assert!(arrived(&ring()[..2], Some(RED), &before, &now) > 0.9);
        assert!(arrived(&ring(), Some(RED), &before, &before) < 0.01);
        // Light yellow on white isn't there just because white looks a bit like it.
        assert!(arrived(&ring(), Some([239, 228, 176]), &before, &before) < 0.01);
        assert!(arrived(&ring()[..2], None, &before, &now) > 0.9);
    }

    #[test]
    fn paint_goes_where_it_stays_inside() {
        let mut picture = sheet(300, 200);
        for spot in along(&ring(), 1.0) {
            dot(&mut picture, spot, 1, RED);
        }
        let area = Area::within(&ring(), 3);
        let pour = area.next_pour(&picture, RED, 20).unwrap();
        assert!(pour.safe && pour.size == area.size(), "{pour:?} of {}", area.size());
        assert!((pour.at.1 - 140).abs() <= 2 && (188..=212).contains(&pour.at.0), "in the middle: {:?}", pour.at);
        // A gap in the outline: the paint would run out.
        dot(&mut picture, (200, 100), 3, WHITE);
        assert!(!area.next_pour(&picture, RED, 20).unwrap().safe);
        // Filled already: nothing to do.
        for y in 100..=180 {
            for x in 150..=250 {
                dot(&mut picture, (x, y), 0, RED);
            }
        }
        assert_eq!(area.next_pour(&picture, RED, 20), None);
        assert!(area.covered(&picture, RED) > 0.999);
    }

    #[test]
    fn a_shape_at_the_edge_of_the_canvas_holds_its_paint() {
        let mut picture = sheet(300, 200);
        // The canvas ends at (100, 50) to (399, 249); the outline runs along its edge.
        let ring = vec![(100, 200), (399, 200), (399, 249), (100, 249), (100, 200)];
        for x in 100..400 {
            dot(&mut picture, (x, 200), 1, RED);
        }
        assert!(Area::within(&ring, 2).next_pour(&picture, RED, 20).unwrap().safe);
    }

    #[test]
    fn hatching_covers_the_inside_and_nothing_else() {
        for ring in [ring(), vec![(200, 60), (290, 200), (110, 200), (200, 60)], (0..=40).map(|i| f64::from(i) / 40.0 * std::f64::consts::TAU).map(|a| ((250.0 + 80.0 * a.cos()) as i32, (150.0 + 60.0 * a.sin()) as i32)).collect()] {
            let mut picture = sheet(320, 220);
            let pen = 11;
            for stroke in hatch(&ring, f64::from(pen)) {
                for spot in along(&stroke, 1.0) {
                    round(&mut picture, spot, pen / 2);
                }
            }
            let covered = Area::within(&ring, 6).covered(&picture, RED);
            assert!(covered > 0.97, "{covered} of {ring:?}");
            let outside = Area::within(&ring, 0);
            let spilled = (0..outside.inside.len()).filter(|i| !outside.inside[*i] && picture.at(outside.spot(*i)).is_some_and(|c| apart(c, RED) < 10.0)).count();
            assert!(spilled < outside.size() / 60, "{spilled} pixels outside");
        }
        assert_eq!(hatch(&ring(), 11.0).len(), 1, "a rectangle needs one stroke");
        // Two towers with a gap between them: nothing lands in the gap.
        let towers = vec![(150, 60), (200, 60), (200, 160), (250, 160), (250, 60), (300, 60), (300, 200), (150, 200), (150, 60)];
        let mut picture = sheet(320, 220);
        hatch(&towers, 9.0).iter().flat_map(|stroke| along(stroke, 1.0)).for_each(|spot| round(&mut picture, spot, 4));
        assert!((203..247).all(|x| (60..157).all(|y| picture.at((x, y)) == Some(WHITE))));
        // What a thick pen left out in the tips, a thin one fills.
        let tip = [(200, 60), (290, 200), (110, 200), (200, 60)];
        let (area, mut picture) = (Area::within(&tip, 3), sheet(320, 220));
        hatch(&tip, 21.0).iter().flat_map(|stroke| along(stroke, 1.0)).for_each(|spot| round(&mut picture, spot, 10));
        let rough = area.covered(&picture, RED);
        gaps(&area, &picture, RED, 4.0).iter().flat_map(|stroke| along(stroke, 1.0)).for_each(|spot| round(&mut picture, spot, 2));
        assert!(area.covered(&picture, RED) > rough + 0.005, "{rough} then {}", area.covered(&picture, RED));
    }

    #[test]
    fn small_pictures_tell_whether_something_changed() {
        let before = sheet(900, 540);
        let mut now = before.clone();
        assert!(now.small().same_as(&before.small()) && now.blank() == Some(WHITE));
        dot(&mut now, (400, 300), 8, RED);
        assert!(!now.small().same_as(&before.small()) && now.blank().is_none());
        // An eye is hardly there on the small picture, but it is there.
        let mut now = before.clone();
        assert!(now.small().exactly(&before.small()));
        dot(&mut now, (400, 300), 2, RED);
        assert!(!now.small().exactly(&before.small()));
        dot(&mut now, (400, 300), 2, [239, 228, 176]);
        assert!(!now.small().exactly(&before.small()), "a pale one as well");
    }
}
