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
    if a == b {
        return 0.0;
    }
    let d = |i: usize| f64::from(a[i]) - f64::from(b[i]);
    (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt()
}

/// Still the same colour for a paint bucket (screens blend a little where the canvas is zoomed).
const SAME: f64 = 14.0;
/// Less than this nobody sees.
const HARDLY: f64 = 24.0;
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

    /// As `same_as`, where each pixel may be as it is in one, in the other, or a blend of both: at an
    /// edge a pixel of a small picture is half of each.
    pub fn is_between(&self, one: &Picture, other: &Picture) -> bool {
        let fits = |is: Rgb, a: Rgb, b: Rgb| (0..3).all(|i| (a[i].min(b[i]).saturating_sub(20)..=a[i].max(b[i]).saturating_add(20)).contains(&is[i]));
        (self.width, self.height) == (one.width, one.height) && self.changed(one).filter(|(spot, was, is)| !fits(*is, *was, other.at(*spot).unwrap_or(*was))).count() <= 3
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

    /// Pixels that have `colour` now and didn't have it `before`, outside of a box (left, top, right,
    /// bottom): paint that ran out. A pen's shadow or a hint that went away doesn't count.
    pub fn spilled(&self, before: &Picture, colour: Rgb, (left, top, right, bottom): (i32, i32, i32, i32)) -> usize {
        self.changed(before)
            .filter(|((x, y), _, _)| *x < left || *x > right || *y < top || *y > bottom)
            .filter(|(_, was, is)| apart(*is, colour) < HARDLY && apart(*was, colour) >= HARDLY)
            .count()
    }

    /// Every pixel that isn't what it was `before`: where it is, what it was, what it is. Of a big
    /// canvas that is little after a stroke, and rows that stayed are passed over at once: it is
    /// compared several times for each.
    pub fn changed<'a>(&'a self, before: &'a Picture) -> impl Iterator<Item = (Spot, Rgb, Rgb)> + 'a {
        let row = self.width.max(1) as usize * 4;
        self.rgba.chunks_exact(row).zip(before.rgba.chunks_exact(row)).zip(self.top..).filter(|((is, was), _)| is != was).flat_map(move |((is, was), y)| {
            is.chunks_exact(4).zip(was.chunks_exact(4)).zip(self.left..).filter(|((is, was), _)| is != was).map(move |((is, was), x)| ((x, y), [was[0], was[1], was[2]], [is[0], is[1], is[2]]))
        })
    }

    fn beyond(&self, other: &Picture, by: u8) -> usize {
        self.changed(other).filter(|(_, was, is)| was.iter().zip(is).any(|(a, b)| a.abs_diff(*b) > by)).count()
    }

    /// The colour most of it has.
    fn paper(&self) -> Option<Rgb> {
        let mut count = std::collections::HashMap::new();
        for c in self.rgba.chunks_exact(4).step_by(53) {
            *count.entry([c[0], c[1], c[2]]).or_insert(0u32) += 1;
        }
        count.into_iter().max_by_key(|(_, count)| *count).map(|(colour, _)| colour)
    }

    /// The one colour of the whole picture, if it has only one. Its rim doesn't count: the canvas'
    /// frame lies there, or its shadow.
    pub fn blank(&self) -> Option<Rgb> {
        let rim = if self.width.min(self.height) > 24 { 4 } else { 0 };
        let first = self.at((self.left + rim, self.top + rim))?;
        (rim..self.height - rim).all(|y| (rim..self.width - rim).all(|x| self.at((self.left + x, self.top + y)).is_some_and(|c| apart(c, first) < SAME))).then_some(first)
    }
}

/// So thin (in pixels of the picture) a stroke may be nowhere as dark as its colour: soft pens
/// share it out between the pixels it lies on, and so does a canvas that is shown bigger or smaller.
const THIN: f64 = 4.0;

/// The share of `path` where the stroke is, `width` pixels wide: the wanted colour where it is
/// known, else any change. Beside the exact pixel counts too: a thin line lies between two.
/// A pen NOVA knows nothing about leaves no trace where it crosses what it drew before.
pub fn arrived(path: &[Spot], colour: Option<Rgb>, width: f64, before: &Picture, now: &Picture) -> f64 {
    let (mut hit, mut all) = (0, 0);
    let paper = if colour.is_none() { before.paper() } else { None };
    for spot in along(path, 5.0) {
        let (Some(was), Some(_)) = (before.at(spot), now.at(spot)) else { continue };
        let near = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];
        let mut seen = near.iter().map(|(dx, dy)| (spot.0 + dx, spot.1 + dy)).filter_map(|spot| Some((before.at(spot)?, now.at(spot)?)));
        let there = match colour {
            // Yellow on white: close to yellow, and closer than the white was.
            Some(wanted) => seen.any(|(ground, c)| apart(c, wanted) < WANTED.min((apart(was, wanted) * 0.6).max(SAME)) || width < THIN && on_the_way(ground, c, wanted)),
            None => seen.any(|(ground, c)| apart(c, ground) > 24.0),
        };
        hit += usize::from(there);
        all += usize::from(there || paper.is_none_or(|paper| apart(was, paper) < 24.0));
    }
    if all == 0 { 1.0 } else { f64::from(hit as u32) / f64::from(all as u32) }
}

/// `now` is the ground with a good part of the colour in it, and nothing else.
fn on_the_way(ground: Rgb, now: Rgb, colour: Rgb) -> bool {
    let part = |i: usize| f64::from(colour[i]) - f64::from(ground[i]);
    let came = |i: usize| f64::from(now[i]) - f64::from(ground[i]);
    let far = apart(ground, colour);
    if far < SAME {
        return false;
    }
    let share = (0..3).map(|i| part(i) * came(i)).sum::<f64>() / (far * far);
    let beside = (0..3).map(|i| (came(i) - share * part(i)).powi(2)).sum::<f64>().sqrt();
    share > 0.25 && share * far > 8.0 && beside < WANTED * 0.5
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

/// What a pen really draws, read off a stroke: its colour and how thick it is. None where the
/// stroke has no straight piece to measure, or left no trace.
pub fn pen(path: &[Spot], before: &Picture, now: &Picture) -> Option<(Rgb, f64)> {
    let mut found: Vec<(usize, Rgb)> = Vec::new();
    for pair in corners(path, ROUNDED).windows(2) {
        let (dx, dy) = towards(pair[0], pair[1]);
        let long = (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
        for share in [0.3, 0.5, 0.7].into_iter().filter(|_| long >= 8.0) {
            let (x, y) = (pair[0].0 + (pair[1].0 - pair[0].0) * share, pair[0].1 + (pair[1].1 - pair[0].1) * share);
            // Across the stroke, from its middle to both sides, as far as something changed.
            let new = |step: i32| {
                let spot = ((x - dy * f64::from(step)).round() as i32, (y + dx * f64::from(step)).round() as i32);
                Some((before.at(spot)?, now.at(spot)?)).filter(|(was, is)| apart(*was, *is) > 24.0).map(|(_, is)| is)
            };
            let Some(middle) = new(0) else { continue };
            let side = |way: i32| (1..60).take_while(|step| new(step * way).is_some()).count();
            // In a narrow tip the way back lies right beside it: there only the other side counts.
            let (one, other) = (side(1), side(-1));
            found.push((if one.abs_diff(other) <= 2 { one + other } else { 2 * one.min(other) } + 1, middle));
        }
    }
    found.sort_unstable();
    let (width, _) = *found.get(found.len() / 2)?;
    // The colour most of them have.
    let ink = found.iter().map(|(_, colour)| *colour).max_by_key(|colour| found.iter().filter(|(_, other)| apart(*other, *colour) < SAME).count())?;
    Some((ink, width as f64))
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
            // Just below and just above: the line itself belongs to it at the top and at the bottom.
            for (from, to) in [0.01, -0.01].into_iter().flat_map(|beside| rows(ring, f64::from(top + y) + beside)) {
                for x in (from.ceil() as i32 - left).max(0)..=(to.floor() as i32 - left).min(width - 1) {
                    inside[(y * width + x) as usize] = true;
                }
            }
        }
        let mut area = Area { left, top, width, height, inside };
        if rim > 0 {
            area.shrink(rim);
        }
        area
    }

    /// So many pixels off all around: what has fewer steps than that to the next pixel outside, up,
    /// down, left or right.
    fn shrink(&mut self, by: i32) {
        let (w, last) = (self.width as usize, self.inside.len() - 1);
        let mut steps: Vec<i32> = self.inside.iter().map(|inside| if *inside { i32::MAX - 1 } else { 0 }).collect();
        for i in (0..=last).filter(|i| self.inside[*i]) {
            let (left, up) = (if i % w > 0 { steps[i - 1] } else { 0 }, if i >= w { steps[i - w] } else { 0 });
            steps[i] = left.min(up) + 1;
        }
        for i in (0..=last).rev().filter(|i| self.inside[*i]) {
            let (right, down) = (if i % w + 1 < w { steps[i + 1] } else { 0 }, if i + w <= last { steps[i + w] } else { 0 });
            steps[i] = steps[i].min(right.min(down) + 1);
        }
        self.inside.iter_mut().zip(steps).for_each(|(inside, steps)| *inside = steps > by);
    }

    pub fn has(&self, spot: Spot) -> bool {
        let (x, y) = (spot.0 - self.left, spot.1 - self.top);
        x >= 0 && y >= 0 && x < self.width && y < self.height && self.inside[(y * self.width + x) as usize]
    }

    pub fn spots(&self) -> impl Iterator<Item = Spot> + '_ {
        (0..self.inside.len()).filter(|i| self.inside[*i]).map(|i| self.spot(i))
    }

    pub fn size(&self) -> usize {
        self.inside.iter().filter(|inside| **inside).count()
    }

    /// How many of its pixels clearly have another colour.
    #[cfg(test)]
    pub fn bare(&self, picture: &Picture, colour: Rgb) -> usize {
        (0..self.inside.len()).filter(|i| self.inside[*i] && picture.at(self.spot(*i)).is_some_and(|c| apart(c, colour) >= WANTED)).count()
    }

    fn spot(&self, i: usize) -> Spot {
        (self.left + (i as i32) % self.width, self.top + (i as i32) / self.width)
    }

    /// Whether so much of it is bare that it is worth telling: of a hair there is no inside to speak of.
    pub fn is_bare(&self, picture: &Picture, colour: Rgb) -> bool {
        let covered = self.covered(picture, colour);
        covered < 0.85 && self.size() as f64 * (1.0 - covered) > 40.0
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

    /// The biggest piece of one colour in there that isn't `colour` yet: where to pour, and
    /// whether the paint would stay inside. None: nothing worth it left.
    pub fn next_pour(&self, picture: &Picture, colour: Rgb, smallest: usize) -> Option<Pour> {
        let mut seen = vec![false; self.inside.len()];
        let mut pieces: Vec<(Vec<usize>, bool)> = Vec::new();
        for start in 0..self.inside.len() {
            if seen[start] || !self.inside[start] {
                continue;
            }
            let Some(seed) = picture.at(self.spot(start)) else {
                seen[start] = true;
                continue;
            };
            // Nobody sees that it isn't quite the colour yet, and pouring changes nothing.
            if apart(seed, colour) < HARDLY {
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
            if piece.len() >= smallest {
                pieces.push((piece, safe));
            }
        }
        pieces.sort_by_key(|(piece, _)| std::cmp::Reverse(piece.len()));
        // A row of single pixels is where two colours meet on a canvas that is shown bigger than it
        // is. The colour on the screen isn't one of the picture there: the bucket would get a
        // neighbour, the outline for example.
        pieces.into_iter().find_map(|(piece, safe)| {
            let (at, deep) = self.deepest(&piece);
            (deep > 1.5).then_some(Pour { at, size: piece.len(), safe })
        })
    }

    /// The pixel of a piece that is farthest from its edge, and how far.
    fn deepest(&self, piece: &[usize]) -> (Spot, f64) {
        let mut inside = vec![false; self.inside.len()];
        for i in piece {
            inside[*i] = true;
        }
        let deep = depths(&inside, self.width as usize);
        let best = piece.iter().copied().max_by(|a, b| deep[*a].total_cmp(&deep[*b])).unwrap_or(0);
        (self.spot(best), f64::from(deep[best]))
    }
}

/// How far every pixel that is `inside` is from the next one that isn't.
fn depths(inside: &[bool], width: usize) -> Vec<f32> {
    const ACROSS: f32 = std::f32::consts::SQRT_2;
    let edge = |i: usize| i % width == 0 || i % width == width - 1 || i < width || i + width >= inside.len();
    let mut deep: Vec<f32> = inside.iter().map(|inside| if *inside { f32::MAX } else { 0.0 }).collect();
    for i in 0..deep.len() {
        if deep[i] > 0.0 {
            deep[i] = if edge(i) { 1.0 } else { deep[i].min((deep[i - 1].min(deep[i - width])) + 1.0).min(deep[i - width - 1].min(deep[i - width + 1]) + ACROSS) };
        }
    }
    for i in (0..deep.len()).rev() {
        if deep[i] > 0.0 && !edge(i) {
            deep[i] = deep[i].min((deep[i + 1].min(deep[i + width])) + 1.0).min(deep[i + width + 1].min(deep[i + width - 1]) + ACROSS);
        }
    }
    deep
}

/// A closed outline and how deep in it every pixel lies: for a pen that is to stay inside.
pub struct Inside {
    area: Area,
    deep: Vec<f32>,
    /// The outline without the points that lie on a straight line between two others.
    corners: Vec<(f64, f64)>,
    canvas: (i32, i32, i32, i32),
}

impl Inside {
    /// `canvas`: left, top, right, bottom of what can be drawn on.
    pub fn of(ring: &[Spot], canvas: (i32, i32, i32, i32)) -> Inside {
        let mut area = Area::within(ring, 0);
        // Where the canvas ends the shape doesn't: nothing can run over there.
        let on = (0..area.inside.len()).map(|i| area.has(kept(area.spot(i), canvas))).collect();
        area.inside = on;
        let deep = depths(&area.inside, area.width as usize);
        // (Any more, and a sun without an outline shows its corners.)
        let mut corners = corners(ring, 0.5);
        if corners.len() > 1 && corners.first() == corners.last() {
            corners.pop();
        }
        Inside { area, deep, corners, canvas }
    }

    /// Pixels from the outline, 0 on it and -1 outside.
    fn at(&self, spot: Spot) -> f64 {
        let (x, y) = (spot.0 - self.area.left, spot.1 - self.area.top);
        if x < 0 || y < 0 || x >= self.area.width || y >= self.area.height { -1.0 } else { f64::from(self.deep[(y * self.area.width + x) as usize] - 1.0) }
    }

    /// Where a spot lies at the left or right, and the upper or lower edge of the canvas.
    fn edges(&self, (x, y): Spot) -> (Option<i32>, Option<i32>) {
        let (left, top, right, bottom) = self.canvas;
        ((x <= left + 1 || x >= right - 2).then_some(x), (y <= top + 1 || y >= bottom - 2).then_some(y))
    }

    /// Where it goes up to the edge of the canvas: along there, `by` pixels less at both ends.
    pub fn at_the_edge(&self, by: f64) -> Vec<Vec<Spot>> {
        self.sides().filter(|side| self.ends(*side)).map(|(a, b)| along(&[a, b], 1.0)).filter(|path| path.len() as f64 > by * 2.0 + 1.0).map(|path| vec![path[by as usize], path[path.len() - 1 - by as usize]]).collect()
    }

    /// A closed path without what `held` says of it: lines along the edge of the canvas, where the
    /// paint can't run out and nobody sees a seam.
    pub fn off_the_edge(&self, path: &[Spot], held: impl Fn(Spot, Spot) -> bool) -> Vec<Vec<Spot>> {
        let mut pieces: Vec<Vec<Spot>> = Vec::new();
        let mut on = false;
        for side in path.windows(2) {
            let needed = !(self.ends((side[0], side[1])) && held(side[0], side[1]));
            match pieces.last_mut().filter(|_| on && needed) {
                Some(piece) => piece.push(side[1]),
                None if needed => pieces.push(side.to_vec()),
                None => {}
            }
            on = needed;
        }
        // Where the path begins it only goes on.
        if pieces.len() > 1 && on && pieces[0][0] == path[0] && path.last() == path.first() {
            let first = pieces.remove(0);
            pieces.last_mut().expect("one is left").extend(&first[1..]);
        }
        pieces
    }

    /// Whether all is of that colour along a line at the edge of the canvas, as far in as a rim goes.
    /// None: of one colour, whichever. Where the line ends the next one covers that: the sky reaches
    /// a pixel into the ground below it.
    pub fn one_colour(&self, picture: &Picture, (a, b): (Spot, Spot), deep: i32, colour: Option<Rgb>) -> bool {
        let (left, top, right, bottom) = self.canvas;
        // From the edge towards the middle.
        let inwards = |at: i32, low: i32, high: i32| if at <= low + 1 { 1 } else if at >= high - 2 { -1 } else { 0 };
        let (dx, dy) = if a.0 == b.0 { (inwards(a.0, left, right), 0) } else { (0, inwards(a.1, top, bottom)) };
        let mut like = colour;
        let line = along(&[a, b], 1.0);
        let middle = line.iter().skip(deep as usize).take(line.len().saturating_sub(2 * deep as usize));
        middle.copied().all(|(x, y)| {
            (-1..=deep).filter_map(|by| picture.at((x + dx * by, y + dy * by))).all(|c| apart(c, *like.get_or_insert(c)) < if colour.is_some() { HARDLY } else { SAME })
        })
    }

    /// The lines of the outline.
    fn sides(&self) -> impl Iterator<Item = (Spot, Spot)> + '_ {
        let whole = |p: (f64, f64)| (p.0 as i32, p.1 as i32);
        (0..self.corners.len()).map(move |i| (whole(self.corners[i]), whole(self.corners[(i + 1) % self.corners.len()])))
    }

    /// Whether a line of the outline is only where the canvas ends: the shape doesn't.
    fn ends(&self, (a, b): (Spot, Spot)) -> bool {
        let (a, b) = (self.edges(a), self.edges(b));
        (a.0.is_some() && a.0 == b.0) || (a.1.is_some() && a.1 == b.1)
    }

    /// From the outline to the point farthest in.
    pub fn most(&self) -> f64 {
        f64::from((0..self.deep.len()).filter(|i| kept(self.area.spot(*i), self.canvas) == self.area.spot(*i)).map(|i| self.deep[i]).fold(1.0, f32::max) - 1.0)
    }

    /// Whether strokes, each as thick as it says, leave nothing out that lies more than `beside`
    /// pixels beside them. In its corners a round pen leaves something out, the more the thicker
    /// it is: that a tip gets a little rounder nobody minds, but between two strokes, soft as
    /// their edges are, nothing may show through. What lies less than `under` pixels in is hidden
    /// by an outline.
    pub fn is_done_by(&self, strokes: &[(Vec<Spot>, f64)], beside: f64, under: f64) -> bool {
        (0..self.deep.len())
            .filter(|i| self.deep[*i] > 0.0 && f64::from(self.deep[*i] - 1.0) >= under)
            .map(|i| self.area.spot(i))
            .filter(|spot| kept(*spot, self.canvas) == *spot)
            .all(|spot| strokes.iter().any(|(path, pen)| path.windows(2).any(|p| aside(spot, p[0], p[1]) <= pen / 2.0 + beside)))
    }

    /// Whether it is inside.
    #[cfg(test)]
    pub fn has(&self, spot: Spot) -> bool {
        self.at(spot) >= 0.0
    }

    /// Whether strokes, each as thick as it says, go no more than `beyond` pixels beyond the outline.
    pub fn holds(&self, strokes: &[(Vec<Spot>, f64)], beyond: f64) -> bool {
        // On the outline itself every other spot lies beside it, rounded.
        strokes.iter().all(|(path, pen)| along(path, 2.0).into_iter().all(|spot| self.at(spot).max(0.0) >= pen / 2.0 - beyond || self.edges(spot) != (None, None)))
    }

    /// How much of what lies at least `by` pixels in has that colour.
    pub fn covered(&self, picture: &Picture, colour: Rgb, by: f64) -> f64 {
        let seen: Vec<Rgb> = (0..self.deep.len()).filter(|i| f64::from(self.deep[*i]) - 1.0 >= by).filter_map(|i| picture.at(self.area.spot(i))).collect();
        if seen.is_empty() { 1.0 } else { seen.iter().filter(|c| apart(**c, colour) < WANTED).count() as f64 / seen.len() as f64 }
    }

    /// The outline `by` pixels further in: along it a pen paints up to the outline and not beyond.
    /// At the edge of the canvas it stays where it is: a sky reaches it. None: the shape is too
    /// narrow for that somewhere.
    pub fn inset(&self, by: f64) -> Option<Vec<Spot>> {
        let n = self.corners.len();
        if n < 3 {
            return None;
        }
        let round = |(x, y): (f64, f64)| (x.round() as i32, y.round() as i32);
        // Rounded to whole pixels, along a curve: a little less than that is as good.
        let free = |spot: Spot| self.at(spot) >= by * 0.6 - 0.8;
        let mut path: Vec<Spot> = Vec::new();
        for i in 0..n {
            let (a, b, c) = (self.corners[(i + n - 1) % n], self.corners[i], self.corners[(i + 1) % n]);
            let (u, v) = (towards(a, b), towards(b, c));
            let s = self.side(b, c);
            let (nu, nv) = ((-u.1 * s, u.0 * s), (-v.1 * s, v.0 * s));
            let same = nu.0 * nv.0 + nu.1 * nv.1;
            let whole = |p: (f64, f64)| (p.0 as i32, p.1 as i32);
            let (one, two) = (self.ends((whole(a), whole(b))), self.ends((whole(b), whole(c))));
            let spots = if one != two {
                // Where the shape meets the edge of the canvas: along that edge, as far as it takes.
                let (way, off) = if one { (u, nv) } else { (v, nu) };
                let turn = way.0 * off.0 + way.1 * off.1;
                let far = by / turn.abs().max(0.06) * turn.signum();
                vec![(b.0 + way.0 * far, b.1 + way.1 * far)]
            } else if (u.0 * v.1 - u.1 * v.0) * s >= -0.2 {
                let far = by / (1.0 + same).max(0.06);
                vec![(b.0 + (nu.0 + nv.0) * far, b.1 + (nu.1 + nv.1) * far)]
            } else {
                // A corner that points inwards: around it.
                vec![(b.0 + nu.0 * by, b.1 + nu.1 * by), (b.0 + nv.0 * by, b.1 + nv.1 * by)]
            };
            let edge = self.edges(round(b));
            path.extend(spots.into_iter().map(round).map(|(x, y)| (edge.0.unwrap_or(x), edge.1.unwrap_or(y))).filter(|spot| free(*spot)));
        }
        path.dedup();
        path.extend(path.first().copied());
        (path.len() > 1 && along(&path, 2.0).into_iter().all(free)).then_some(path)
    }

    /// Which side of a line of the outline is in: 1 is its right. Outlines that cross themselves
    /// turn around.
    fn side(&self, b: (f64, f64), c: (f64, f64)) -> f64 {
        let v = towards(b, c);
        // At several spots: a needle is less than two pixels wide where it ends.
        let at = |s: f64| [0.1, 0.3, 0.5, 0.7, 0.9].map(|t| self.at(((b.0 + (c.0 - b.0) * t - v.1 * s * 2.0).round() as i32, (b.1 + (c.1 - b.1) * t + v.0 * s * 2.0).round() as i32))).iter().sum::<f64>();
        if at(1.0) >= at(-1.0) { 1.0 } else { -1.0 }
    }

    /// What goes on inside of a rim drawn right on the outline with a pen `fine` pixels wide: along
    /// each side a little further in, with a pen twice as wide. In a tip where that one has no room
    /// the fine one goes between the two sides. Second: how wide the pen is.
    pub fn insets(&self, fine: f64) -> Vec<(Vec<Spot>, f64)> {
        const MOST: usize = 10;
        let by = fine - 1.0;
        let near: Vec<(Spot, Spot)> = self.sides().filter(|side| !self.ends(*side)).collect();
        // Rounded to whole pixels it may be a little less.
        let room = |spot: &Spot, by: f64| self.at(*spot) >= 0.0 && near.iter().all(|(a, b)| aside(*spot, *a, *b) >= by - 0.75);
        let long = |path: &[Spot]| path.windows(2).map(|p| f64::from(p[1].0 - p[0].0).hypot(f64::from(p[1].1 - p[0].1))).sum::<f64>();
        let mut pieces: Vec<(Vec<Spot>, f64)> = Vec::new();
        for i in 0..self.corners.len() {
            let (b, c) = (self.corners[i], self.corners[(i + 1) % self.corners.len()]);
            let (v, s) = (towards(b, c), self.side(b, c));
            let ends = [b, c].map(|p| {
                let edge = self.edges((p.0 as i32, p.1 as i32));
                (edge.0.unwrap_or((p.0 - v.1 * s * by).round() as i32), edge.1.unwrap_or((p.1 + v.0 * s * by).round() as i32))
            });
            let spots = along(&ends, 1.0);
            let mut kinds: Vec<(i32, Spot)> = spots.into_iter().map(|spot| (if room(&spot, by) { 2 } else { i32::from(room(&spot, 1.0)) }, spot)).collect();
            // Where there is just about room it changes from pixel to pixel.
            let some = |spots: &[(i32, Spot)]| spots.iter().any(|(kind, _)| *kind > 0);
            let holes: Vec<usize> = (3..kinds.len().saturating_sub(3)).filter(|i| kinds[*i].0 == 0 && some(&kinds[i - 3..*i]) && some(&kinds[i + 1..i + 4])).collect();
            holes.into_iter().for_each(|i| kinds[i].0 = 1);
            for few in kinds.chunk_by_mut(|a, b| a.0 == b.0).filter(|part| part[0].0 == 2 && part.len() < 6) {
                few.iter_mut().for_each(|(kind, _)| *kind = 1);
            }
            for part in kinds.chunk_by(|a, b| a.0 == b.0) {
                let (from, to) = (part[0].1, part[part.len() - 1].1);
                let (pen, least) = match part[0].0 {
                    2 => (fine * 2.0, by * 0.6),
                    1 => (fine, 1.0),
                    _ => continue,
                };
                // Between two sides once is enough.
                let there = |spot: &Spot| pieces.iter().any(|(path, wide)| path.windows(2).any(|p| aside(*spot, p[0], p[1]) <= wide / 2.0 - 0.5));
                if pen == fine && (part.len() < 4 || part.iter().all(|(_, spot)| there(spot))) {
                    continue;
                }
                // On from the last one, across a corner that points inwards as well.
                let near = |last: &Spot| f64::from(last.0 - from.0).hypot(f64::from(last.1 - from.1)) <= by * 3.0 && along(&[*last, from], 1.0).iter().all(|spot| room(spot, least));
                match pieces.iter_mut().rev().find(|(_, wide)| *wide == pen).filter(|(path, _)| path.last().is_some_and(near)) {
                    Some((path, _)) => path.extend([from, to]),
                    None => pieces.push((vec![from, to], pen)),
                }
            }
        }
        pieces.sort_by(|a, b| long(&b.0).total_cmp(&long(&a.0)));
        pieces.truncate(MOST);
        pieces
    }

    /// Whether a path further in still goes into every corner: a long thin tip is cut off there.
    pub fn has_tips(&self, path: &[Spot], by: f64) -> bool {
        self.corners.iter().all(|c| path.windows(2).any(|p| aside((c.0 as i32, c.1 as i32), p[0], p[1]) <= by * 3.0 + 2.0))
    }

    /// The middle of a narrow shape (a ray of the sun, a bar) from end to end, as far as a pen `pen`
    /// pixels wide has room there. None: it isn't one single strand.
    pub fn spine(&self, pen: f64) -> Option<Vec<Spot>> {
        let (w, h) = (self.area.width as usize, self.area.height as usize);
        let lies = w >= h;
        let mut path: Vec<Spot> = Vec::new();
        for a in 0..if lies { w } else { h } {
            let across: Vec<usize> = (0..if lies { h } else { w }).map(|b| if lies { b * w + a } else { a * w + b }).filter(|i| self.deep[*i] > 0.0).collect();
            let (Some(first), Some(last)) = (across.first(), across.last()) else { continue };
            if (last - first) / if lies { w } else { 1 } + 1 != across.len() {
                return None;
            }
            // Of several that are as deep the one in between.
            let most = across.iter().map(|i| self.deep[*i]).fold(0.0, f32::max);
            let deepest: Vec<usize> = across.into_iter().filter(|i| self.deep[*i] > most - 0.5).collect();
            if f64::from(most) - 1.0 >= pen / 2.0 - 1.5 {
                path.push(self.area.spot(deepest[deepest.len() / 2]));
            }
        }
        let path: Vec<Spot> = corners(&path, ROUNDED).into_iter().map(|(x, y)| (x as i32, y as i32)).collect();
        (path.len() > 1).then_some(path)
    }
}

/// How far a point lies beside a line.
pub fn aside(spot: Spot, a: Spot, b: Spot) -> f64 {
    let (dx, dy) = (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
    let (px, py) = (f64::from(spot.0 - a.0), f64::from(spot.1 - a.1));
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 { ((px * dx + py * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
    (px - dx * t).hypot(py - dy * t)
}

/// The nearest spot a stroke can go to: its middle never lies on the canvas' outermost pixel.
fn kept((x, y): Spot, (left, top, right, bottom): (i32, i32, i32, i32)) -> Spot {
    (x.min(right - 2).max(left + 1), y.min(bottom - 2).max(top + 1))
}

/// The way from one point to another, one step long.
fn towards(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx.hypot(dy).max(f64::MIN_POSITIVE);
    (dx / length, dy / length)
}

/// What lies less than that beside a line is only how it was rounded to whole pixels.
const ROUNDED: f64 = 0.8;

/// The points of a path that matter: more than `hair` pixels beside the line between two others.
fn corners(path: &[Spot], hair: f64) -> Vec<(f64, f64)> {
    let at = |i: usize| (f64::from(path[i].0), f64::from(path[i].1));
    let mut keep = vec![false; path.len()];
    let mut open = Vec::new();
    if let Some(last) = path.len().checked_sub(1) {
        (keep[0], keep[last]) = (true, true);
        open.push((0, last));
    }
    while let Some((from, to)) = open.pop() {
        let off = |i: usize| aside(path[i], path[from], path[to]);
        if let Some(far) = (from + 1..to).max_by(|a, b| off(*a).total_cmp(&off(*b))).filter(|i| off(*i) > hair) {
            keep[far] = true;
            open.extend([(from, far), (far, to)]);
        }
    }
    (0..path.len()).filter(|i| keep[*i]).map(at).collect()
}

/// Where to pour paint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pour {
    pub at: Spot,
    pub size: usize,
    /// It stays inside the shape.
    pub safe: bool,
}

/// From where to where a line at height `y` runs inside of a closed outline, from left to right.
/// Where an outline crosses itself (a star in one go) the middle is inside as well.
fn rows(ring: &[Spot], y: f64) -> Vec<(f64, f64)> {
    let mut crossings: Vec<(f64, i32)> = Vec::new();
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (ay, by) = (f64::from(a.1), f64::from(b.1));
        if (ay <= y) != (by <= y) {
            crossings.push((f64::from(a.0) + (y - ay) / (by - ay) * f64::from(b.0 - a.0), if by > ay { 1 } else { -1 }));
        }
    }
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut out, mut around, mut from) = (Vec::new(), 0, 0.0);
    for (x, turn) in crossings {
        if around == 0 {
            from = x;
        }
        around += turn;
        if around == 0 {
            out.push((from, x));
        }
    }
    out
}

/// What shows through after pouring: the soft edges of what lay there before, a hair wide and too
/// thin for the bucket. A stroke along each, and how thick.
/// `inside`: no stroke goes beyond it. `area` is a little smaller: along the rim there are always some.
/// Second: what is more than a hair, an old outline for example, as left, top, right, bottom.
#[allow(clippy::type_complexity)]
pub fn hairs(inside: &Inside, area: &Area, picture: &Picture, colour: Rgb) -> (Vec<(Vec<Spot>, f64)>, Vec<(i32, i32, i32, i32)>) {
    /// Pieces of a dashed hair this near belong together.
    const CELL: i32 = 7;
    const MOST: usize = 14;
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
        let mut ends = [i32::MAX, i32::MIN, i32::MAX, i32::MIN];
        for group in groups.values() {
            let (count, x, y) = group.iter().fold((0, 0, 0), |sum, i| (sum.0 + cells[*i].0, sum.1 + cells[*i].1, sum.2 + cells[*i].2));
            path.push(((x / count) as i32, (y / count) as i32));
            ends = group.iter().map(|i| cells[*i].3).fold(ends, |r, c| [r[0].min(c[0]), r[1].max(c[1]), r[2].min(c[2]), r[3].max(c[3])]);
        }
        let patch = (ends[0], ends[2], ends[1], ends[3]);
        // A few pixels nobody sees.
        let bare: i64 = piece.iter().map(|i| cells[*i].0).sum();
        if bare < 8 {
            continue;
        }
        if path.len() == 1 {
            path = if lies { vec![(ends[0], path[0].1), (ends[1], path[0].1)] } else { vec![(path[0].0, ends[2]), (path[0].0, ends[3])] };
        }
        // On up to the rim, where it was left out.
        for (end, next) in [(0, 1), (path.len() - 1, path.len() - 2)] {
            let (a, b) = (path[next], path[end]);
            let (dx, dy) = towards((f64::from(a.0), f64::from(a.1)), (f64::from(b.0), f64::from(b.1)));
            let on = if lies { f64::from(if dx < 0.0 { b.0 - ends[0] } else { ends[1] - b.0 }) / dx.abs().max(0.5) } else { f64::from(if dy < 0.0 { b.1 - ends[2] } else { ends[3] - b.1 }) / dy.abs().max(0.5) };
            let far = on.max(0.0) + f64::from(INSET);
            path[end] = (b.0 + (dx * far).round() as i32, b.1 + (dy * far).round() as i32);
        }
        // How thick: to the bare pixel that lies farthest beside it.
        let mut beside = 0.0f64;
        for cell in &piece {
            let (left, top) = ((*cell as i32) % columns * CELL, (*cell as i32) / columns * CELL);
            for (x, y) in (top..(top + CELL).min(area.height)).flat_map(|y| (left..(left + CELL).min(area.width)).map(move |x| (x, y))) {
                let i = (y * area.width + x) as usize;
                if area.inside[i] && picture.at(area.spot(i)).is_some_and(|c| apart(c, colour) >= SAME) {
                    beside = beside.max(path.windows(2).map(|p| aside(area.spot(i), p[0], p[1])).fold(f64::MAX, f64::min));
                }
            }
        }
        let thick = (beside * 2.0 + 3.0).max(5.0);
        // Not a hair but a patch, or it would run over the rim: that is for the pen that fills.
        let mut hair = None;
        if thick <= 24.0 {
            let mut spots = along(&path, 1.0);
            let fits = |spot: &Spot| inside.at(*spot) >= thick / 2.0 - 1.0;
            let from = spots.iter().position(fits).unwrap_or(spots.len());
            let to = spots.iter().rposition(fits).map_or(from, |to| to + 1);
            // What falls away at the ends lies in the rim, or it wasn't only a hair's end.
            let lost = spots[..from].iter().chain(&spots[to..]).any(|spot| area.has(*spot));
            spots = spots[from..to].to_vec();
            if !lost && !spots.is_empty() && spots.iter().all(fits) {
                hair = Some((corners(&spots, ROUNDED).into_iter().map(|(x, y)| (x as i32, y as i32)).collect(), thick));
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
    // Where it went out and came back in further on, it now runs along the box' edge and back
    // again: a line where there is nothing of the shape.
    let along_edge = |a: Spot, b: Spot, c: Spot| (a.0 == b.0 && b.0 == c.0 && (b.0 == left || b.0 == right) && (b.1 - a.1) * (c.1 - b.1) <= 0) || (a.1 == b.1 && b.1 == c.1 && (b.1 == top || b.1 == bottom) && (b.0 - a.0) * (c.0 - b.0) <= 0);
    while let Some(back) = (0..ring.len()).filter(|_| ring.len() > 2).find(|i| along_edge(ring[(i + ring.len() - 1) % ring.len()], ring[*i], ring[(i + 1) % ring.len()])) {
        ring.remove(back);
    }
    ring.extend(ring.first().copied());
    ring
}

/// What of a path lies in a box: one piece, or several where it leaves the box and comes back.
pub fn pieces(path: &[Spot], (left, top, right, bottom): (i32, i32, i32, i32)) -> Vec<Vec<Spot>> {
    let within = |p: Spot| (left..=right).contains(&p.0) && (top..=bottom).contains(&p.1);
    if path.iter().copied().all(within) {
        return if path.is_empty() { Vec::new() } else { vec![path.to_vec()] };
    }
    let mut out: Vec<Vec<Spot>> = Vec::new();
    // Whether the next line goes on where the last one ended.
    let mut on = false;
    for pair in path.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
        // The part of the line that lies on the right side of all four edges.
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for (way, room) in [(-dx, a.0 - left), (dx, right - a.0), (-dy, a.1 - top), (dy, bottom - a.1)] {
            let share = f64::from(room) / way;
            if way < 0.0 {
                from = from.max(share);
            } else if way > 0.0 {
                to = to.min(share);
            } else if room < 0 {
                to = -1.0;
            }
        }
        if from >= to {
            on = false;
            continue;
        }
        let at = |share: f64| (a.0 + (dx * share).round() as i32, a.1 + (dy * share).round() as i32);
        match out.last_mut().filter(|_| on) {
            Some(piece) => piece.push(at(to)),
            None => out.push(vec![at(from), at(to)]),
        }
        on = to >= 1.0;
    }
    // Of a closed one the end goes on with the beginning, unless that lies on the edge and left there.
    if on && out.len() > 1 && path.first() == path.last() && out[0].first() == path.first() {
        let first = out.remove(0);
        out.last_mut().into_iter().for_each(|last| last.extend(&first[1..]));
    }
    out
}

/// Strokes with a pen `pen` pixels wide over what of the area doesn't have the colour yet: the
/// tips and corners a thick pen didn't reach. Back and forth, one for each piece.
pub fn gaps(area: &Area, picture: &Picture, colour: Rgb, pen: f64) -> Vec<Vec<Spot>> {
    const MOST: usize = 40;
    // In a flat tip the next row begins where this one ends, or a little further on.
    let reach = pen as i32;
    // Each with how much of it is bare.
    let mut strokes: Vec<(i32, Vec<Spot>)> = Vec::new();
    // The runs of the row above: from, to, which stroke.
    let mut above: Vec<(i32, i32, usize)> = Vec::new();
    for y in (0..area.height).step_by((pen * 0.6).round().max(1.0) as usize) {
        let mut here = Vec::new();
        let mut run: Option<(i32, i32)> = None;
        for x in 0..=area.width {
            let spot = (area.left + x, area.top + y);
            let bare = x < area.width && area.inside[(y * area.width + x) as usize] && picture.at(spot).is_some_and(|c| apart(c, colour) >= HARDLY);
            run = match (run, bare) {
                (Some((from, _)), true) => Some((from, spot.0)),
                (None, true) => Some((spot.0, spot.0)),
                (Some((from, to)), false) => {
                    // A pixel or two is the soft edge of a stroke.
                    if to - from >= 2 {
                        let below = above.iter().position(|(a, b, _)| *a <= to + reach && *b >= from - reach).map(|at| above.remove(at).2);
                        let stroke = below.unwrap_or_else(|| {
                            strokes.push((0, Vec::new()));
                            strokes.len() - 1
                        });
                        let (bare, path) = &mut strokes[stroke];
                        *bare += to - from + 1;
                        // On from the end that is nearer.
                        let back = path.last().is_some_and(|last| (last.0 - to).abs() < (last.0 - from).abs());
                        path.extend(if back { [(to, spot.1), (from, spot.1)] } else { [(from, spot.1), (to, spot.1)] });
                        here.push((from, to, stroke));
                    }
                    None
                }
                (None, false) => None,
            };
        }
        above = here;
    }
    strokes.sort_by_key(|(bare, _)| std::cmp::Reverse(*bare));
    strokes.truncate(MOST);
    strokes.into_iter().map(|(_, path)| path).collect()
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
        let mut fit: Vec<(f64, f64)> = rows(ring, row + 0.01).into_iter().map(|(from, to)| (from + half, to - half)).collect();
        for share in [-0.95, -0.6, 0.6, 0.95] {
            let near = rows(ring, row + share * half + 0.01);
            let reach = half * f64::sqrt(1.0 - share * share);
            fit = fit.into_iter().flat_map(|(from, to)| near.iter().map(move |(a, b)| (from.max(a + reach), to.min(b - reach))).collect::<Vec<_>>()).filter(|(from, to)| to >= from).collect();
        }
        fit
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
        let share = arrived(&ring(), Some(RED), 4.0, &before, &now);
        assert!((0.6..0.85).contains(&share), "{share}");
        assert!(arrived(&ring()[..2], Some(RED), 4.0, &before, &now) > 0.9);
        assert!(arrived(&ring(), Some(RED), 4.0, &before, &before) < 0.01);
        // Light yellow on white isn't there just because white looks a bit like it.
        assert!(arrived(&ring(), Some([239, 228, 176]), 4.0, &before, &before) < 0.01);
        assert!(arrived(&ring()[..2], None, 4.0, &before, &now) > 0.9);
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
        // Bare is a surface, not the ragged edge of a needle.
        let (needle, empty) = (Area::within(&[(150, 60), (156, 60), (153, 200), (150, 60)], 2), sheet(320, 220));
        assert!(needle.size() > 40 && Area::within(&ring(), 6).is_bare(&empty, RED) && needle.is_bare(&empty, RED));
        let mut ragged = empty;
        along(&[(153, 60), (153, 75)], 1.0).into_iter().for_each(|spot| round(&mut ragged, spot, 1));
        assert!(needle.covered(&ragged, RED) < 0.85 && !needle.is_bare(&ragged, RED), "{} of {}", needle.covered(&ragged, RED), needle.size());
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
        // Many rows, but one stroke for each piece: nothing stays bare because there were too many.
        let far = [(150, 60), (390, 60), (150, 240), (150, 60)];
        let (area, mut picture) = (Area::within(&far, 3), sheet(320, 220));
        let strokes = gaps(&area, &picture, RED, 4.0);
        assert_eq!(strokes.len(), 1);
        strokes.iter().flat_map(|stroke| along(stroke, 1.0)).for_each(|spot| round(&mut picture, spot, 2));
        assert!(area.covered(&picture, RED) > 0.99);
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

    /// A stroke of a soft brush, `pen` pixels wide: its edge is shared out between the pixels.
    fn soft(picture: &mut Picture, path: &[Spot], pen: f64, colour: Rgb) {
        for i in 0..(picture.width * picture.height) {
            let spot = (picture.left + i % picture.width, picture.top + i / picture.width);
            let far = path.windows(2).map(|p| aside(spot, p[0], p[1])).fold(f64::MAX, f64::min);
            let share = (pen / 2.0 + 0.5 - far).clamp(0.0, 1.0).min(pen);
            let was = picture.at(spot).unwrap();
            dot(picture, spot, 0, [0, 1, 2].map(|i| (f64::from(was[i]) * (1.0 - share) + f64::from(colour[i]) * share).round() as u8));
        }
    }

    #[test]
    fn a_thin_line_counts_though_it_is_only_half_as_dark() {
        let before = sheet(300, 200);
        for (path, pen) in [([(150, 100), (290, 133)], 1.0), ([(150, 100), (290, 100)], 0.5), ([(150, 60), (170, 240)], 0.6)] {
            let mut now = before.clone();
            soft(&mut now, &path, pen, [0, 0, 0]);
            assert!(arrived(&path, Some([0, 0, 0]), pen, &before, &now) > 0.95, "{pen} px");
            // Another colour isn't the one that was meant, and what isn't there isn't there.
            assert!(arrived(&path, Some(RED), pen, &before, &now) < 0.1);
            assert!(arrived(&path, Some([0, 0, 0]), pen, &before, &before) < 0.01);
            // Of a thick stroke more has to be there than a shade.
            assert!(arrived(&path, Some([0, 0, 0]), 9.0, &before, &now) < 0.9 || pen == 1.0);
        }
    }

    #[test]
    fn a_pen_of_one_colour_leaves_no_trace_on_its_own_ink() {
        let mut before = sheet(300, 200);
        soft(&mut before, &[(120, 100), (380, 100)], 40.0, [0, 0, 0]);
        let path = [(200, 60), (200, 160)];
        let mut now = before.clone();
        soft(&mut now, &path, 5.0, [0, 0, 0]);
        assert!(arrived(&path, None, 5.0, &before, &now) > 0.95);
        assert!(arrived(&path, None, 5.0, &before, &before) < 0.01);
    }

    #[test]
    fn a_stroke_tells_which_pen_drew_it() {
        let before = sheet(300, 200);
        for thick in [3.0, 9.0, 24.0] {
            let mut now = before.clone();
            soft(&mut now, &ring(), thick, [0, 0, 0]);
            let (ink, real) = pen(&ring(), &before, &now).unwrap();
            assert!(ink == [0, 0, 0] && (real - thick).abs() <= 1.5, "{real} for {thick}: {ink:?}");
        }
        assert!(pen(&ring(), &before, &before).is_none());
        // A small star: in its points one stroke lies right beside the other.
        let star = [(200, 100), (203, 109), (214, 107), (207, 116), (214, 124), (203, 123), (200, 132), (197, 123), (186, 124), (193, 116), (186, 107), (197, 109), (200, 100)];
        let mut now = before.clone();
        soft(&mut now, &star, 5.0, [0, 0, 0]);
        let (_, real) = pen(&star, &before, &now).unwrap();
        assert!((real - 5.0).abs() <= 2.5, "{real}");
    }

    #[test]
    fn a_star_in_one_go_has_a_middle() {
        let star: Vec<Spot> = (0..=5).map(|i| f64::from(i) * 0.8 * std::f64::consts::PI).map(|a| ((250.0 + 80.0 * a.sin()).round() as i32, (150.0 - 80.0 * a.cos()).round() as i32)).collect();
        let area = Area::within(&star, 3);
        assert!(area.has((250, 150)) && area.has((250, 90)) && !area.has((250, 210)));
        // The line itself belongs to it, at the top as at the bottom.
        let area = Area::within(&ring(), 0);
        assert!(area.has((200, 100)) && area.has((200, 180)) && !area.has((200, 99)) && !area.has((200, 181)));
    }

    #[test]
    fn nothing_is_poured_on_the_seam_between_two_colours() {
        let mut picture = sheet(300, 200);
        for x in 150..=250 {
            (100..=180).for_each(|y| dot(&mut picture, (x, y), 0, RED));
            // Where white and red met, the canvas shows a row of something in between.
            dot(&mut picture, (x, 140), 0, [246, 140, 145]);
        }
        let area = Area::within(&ring(), 3);
        assert_eq!(area.next_pour(&picture, RED, 14), None);
        (150..=250).for_each(|x| dot(&mut picture, (x, 141), 1, WHITE));
        assert!(area.next_pour(&picture, RED, 14).is_some_and(|pour| picture.at(pour.at) == Some(WHITE)));
        // Nobody sees that this isn't quite red: pouring there would change nothing.
        (150..=250).for_each(|x| dot(&mut picture, (x, 141), 1, [230, 34, 40]));
        assert_eq!(area.next_pour(&picture, RED, 14), None);
    }

    #[test]
    fn a_pen_further_in_stays_inside() {
        const CANVAS: (i32, i32, i32, i32) = (100, 50, 400, 250);
        let circle: Vec<Spot> = (0..=48).map(|i| f64::from(i) / 48.0 * std::f64::consts::TAU).map(|a| ((250.0 + 60.0 * a.cos()).round() as i32, (150.0 + 50.0 * a.sin()).round() as i32)).collect();
        let towers = vec![(150, 60), (200, 60), (200, 160), (250, 160), (250, 60), (300, 60), (300, 200), (150, 200), (150, 60)];
        for ring in [ring(), circle, towers, vec![(200, 60), (290, 200), (110, 200), (200, 60)]] {
            let inside = Inside::of(&ring, CANVAS);
            for by in [1.0, 3.0, 8.0] {
                let path = inside.inset(by).unwrap_or_else(|| panic!("{by} in {ring:?}"));
                assert!(path.first() == path.last());
                for spot in along(&path, 1.0) {
                    let far = ring.windows(2).map(|p| aside(spot, p[0], p[1])).fold(f64::MAX, f64::min);
                    assert!(inside.at(spot) >= 0.0 && far > by * 0.7 - 1.0 && far < by * 2.5 + 1.5, "{spot:?}: {far} for {by} in {ring:?}");
                }
            }
            // Far wider than the shape itself: there is no such path.
            assert!(inside.inset(inside.most() * 2.0 + 2.0).is_none(), "{ring:?}");
        }
        // A sky reaches the edge of the canvas: there it stays, only its lower side moves.
        let sky = Inside::of(&[(101, 51), (398, 51), (398, 150), (101, 150), (101, 51)], CANVAS);
        assert_eq!(sky.inset(5.0).unwrap(), [(101, 51), (398, 51), (398, 145), (101, 145), (101, 51)]);
        // A round hill or a cloud, cut off there: along the edge as far as it goes.
        let cloud = Inside::of(&[(150, 51), (350, 51), (300, 80), (200, 80), (150, 51)], CANVAS).inset(3.0).unwrap();
        assert_eq!((cloud[0], cloud[1]), ((156, 51), (344, 51)));
    }

    #[test]
    fn a_path_that_leaves_the_canvas_comes_back_where_it_does() {
        const BOX: (i32, i32, i32, i32) = (0, 0, 100, 100);
        assert_eq!(pieces(&[(10, 10), (90, 90)], BOX), [[(10, 10), (90, 90)]]);
        assert_eq!(pieces(&[(50, 50)], BOX), [[(50, 50)]]);
        assert_eq!(pieces(&[(50, 50), (150, 50), (150, 80), (50, 80)], BOX), [[(50, 50), (100, 50)], [(100, 80), (50, 80)]]);
        assert_eq!(pieces(&[(-50, 50), (150, 50)], BOX), [[(0, 50), (100, 50)]]);
        assert!(pieces(&[(150, 50), (50, 150)], BOX).is_empty() && pieces(&[(150, 50)], BOX).is_empty() && pieces(&[], BOX).is_empty());
        // It only touches the edge: nothing to draw.
        assert!(pieces(&[(150, 20), (100, 50), (150, 80)], BOX).is_empty());
        // A closed one that began inside is one piece, not two.
        assert_eq!(pieces(&[(80, 50), (120, 50), (120, 20), (40, 20), (80, 50)], BOX), [[(100, 20), (40, 20), (80, 50), (100, 50)]]);
        // One that began on the edge and left right there: no line from its end to where it comes back.
        assert_eq!(pieces(&[(60, 100), (40, 150), (40, 20), (80, 20), (60, 100)], BOX), [[(40, 100), (40, 20), (80, 20), (60, 100)]]);
        assert_eq!(pieces(&[(60, 100), (40, 150), (40, 20), (150, 20), (150, 60), (60, 100)], BOX), [vec![(40, 100), (40, 20), (100, 20)], vec![(100, 82), (60, 100)]]);
        assert_eq!(cut(&[(-100, 100), (50, 25), (200, 100), (-100, 100)], BOX), [(0, 50), (50, 25), (100, 50), (100, 100), (0, 100), (0, 50)]);
        // Out on the right, around a corner out there and back in below: no line up the edge.
        assert_eq!(cut(&[(50, 50), (130, 50), (130, 10), (150, 10), (150, 90), (50, 90), (50, 50)], BOX), [(50, 50), (100, 50), (100, 90), (50, 90), (50, 50)]);
    }

    #[test]
    fn a_ray_of_the_sun_is_drawn_through_its_middle() {
        let ray = [(150, 96), (340, 122), (148, 104), (150, 96)];
        let inside = Inside::of(&ray, (100, 50, 400, 250));
        let path = inside.spine(5.0).unwrap();
        assert!(along(&path, 1.0).into_iter().all(|spot| inside.at(spot) >= 0.0), "{path:?}");
        assert!(path.iter().any(|p| p.0 < 156) && path.iter().any(|p| p.0 > 220), "{path:?}");
        // A fork isn't one strand.
        assert!(Inside::of(&[(150, 60), (300, 60), (300, 80), (170, 80), (170, 100), (300, 100), (300, 120), (150, 120), (150, 60)], (100, 50, 400, 250)).spine(5.0).is_none());
    }

    #[test]
    fn along_a_rim_nothing_is_left_out_up_to_the_tips() {
        // A splinter, one the canvas cuts off, a star.
        let shapes: [&[Spot]; 3] = [
            &[(120, 60), (380, 160), (374, 172), (120, 60)],
            &[(101, 100), (101, 104), (330, 200), (330, 186), (101, 100)],
            &[(250, 70), (262, 130), (320, 150), (262, 165), (250, 230), (238, 165), (180, 150), (238, 130), (250, 70)],
        ];
        for ring in shapes {
            let inside = Inside::of(ring, (100, 50, 400, 250));
            let strokes: Vec<(Vec<Spot>, f64)> = [(ring.to_vec(), 4.0)].into_iter().chain(inside.insets(4.0)).collect();
            assert!(inside.holds(&strokes, 3.0) && strokes.len() <= 11, "{strokes:?}");
            // As far in as the rim and the wide pen go together.
            let left: Vec<Spot> = (0..inside.deep.len()).filter(|i| inside.deep[*i] > 0.0 && inside.deep[*i] < 7.0).map(|i| inside.area.spot(i)).filter(|spot| kept(*spot, inside.canvas) == *spot && strokes.iter().all(|(path, pen)| path.windows(2).all(|p| aside(*spot, p[0], p[1]) > pen / 2.0 + 0.5))).collect();
            assert!(left.len() <= 2, "{left:?}");
        }
    }

    #[test]
    fn a_hair_is_painted_over_and_the_rim_left_alone() {
        let bare = |specks: &[(Spot, Spot)]| {
            let mut picture = sheet(300, 200);
            (100..=180).for_each(|y| (150..=250).for_each(|x| dot(&mut picture, (x, y), 0, RED)));
            specks.iter().for_each(|(a, b)| along(&[*a, *b], 1.0).into_iter().for_each(|spot| dot(&mut picture, spot, 1, WHITE)));
            picture
        };
        let (inside, area) = (Inside::of(&ring(), (100, 50, 400, 250)), Area::within(&ring(), 3 + INSET));
        for specks in [&[((160, 140), (240, 140))][..], &[((180, 110), (220, 170))], &[((200, 130), (202, 130))]] {
            let mut picture = bare(specks);
            let (strokes, patches) = hairs(&inside, &area, &picture, RED);
            assert!(strokes.len() == 1 && patches.is_empty(), "{specks:?}: {strokes:?} {patches:?}");
            let around = picture.clone();
            strokes.iter().for_each(|(path, pen)| soft(&mut picture, path, *pen, RED));
            assert!(area.covered(&picture, RED) > 0.999, "{specks:?}: {strokes:?}");
            assert_eq!(picture.spilled(&around, RED, (150, 100, 250, 180)), 0, "{specks:?}: {strokes:?}");
        }
    }

    #[test]
    fn only_paint_that_ran_out_counts_as_spilled() {
        let before = sheet(300, 200);
        let mut now = before.clone();
        (100..=180).for_each(|y| (150..=250).for_each(|x| dot(&mut now, (x, y), 0, RED)));
        assert_eq!(now.spilled(&before, RED, (150, 100, 250, 180)), 0);
        // A hint or the pointer's ring appeared beside it: that isn't paint.
        dot(&mut now, (320, 100), 10, [243, 243, 243]);
        assert_eq!(now.spilled(&before, RED, (150, 100, 250, 180)), 0);
        dot(&mut now, (320, 200), 5, RED);
        assert_eq!(now.spilled(&before, RED, (150, 100, 250, 180)), 121);
    }
}
