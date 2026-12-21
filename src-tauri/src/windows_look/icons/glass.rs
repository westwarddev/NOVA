//! What NOVA's tiles and folders are made of: six materials, drawn pixel by pixel from the
//! distance to the shape's edge. So every size of an icon gets its own crisp rim instead of a
//! scaled one. An icon can't blur what lies behind it; the glass is see-through and carries its
//! fog, its light and its rim itself.

use serde::{Deserialize, Serialize};

use super::picture::{Picture, Pixel};

pub type Color = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    /// Nebelglas: dark fog, a glow from below.
    Fog,
    /// Klarglas: almost only rim and light.
    Clear,
    /// Milchglas: bright.
    Milk,
    /// Graphit: dark and solid.
    Graphite,
    /// Farbglas: the whole tile in the logo's color.
    Color,
    /// Kiln: nearly black, fine dots, an ember in the corner.
    Kiln,
}

impl Style {
    pub const ALL: [Self; 6] = [Self::Fog, Self::Clear, Self::Milk, Self::Graphite, Self::Color, Self::Kiln];

    pub fn bright(self) -> bool {
        self == Self::Milk
    }
}

/// Where the color in the glass comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TintFrom {
    None,
    Logo,
    /// NOVA's accent or a color of the wallpaper: the page says which one it is right now.
    Accent,
    Wallpaper,
}

/// Everything the user can set about the tiles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub style: Style,
    /// 0 (nearly square) to 100 (a circle).
    pub corners: u8,
    /// How much of the tile the logo takes, in percent.
    pub logo: u8,
    pub tint: TintFrom,
    /// The color for `Accent` and `Wallpaper`, as #rrggbb.
    pub color: String,
    /// How strong the tint is, in percent.
    pub strength: u8,
    /// Square pictures (most games) fill the whole tile instead of lying in it.
    pub fill: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { style: Style::Fog, corners: 46, logo: 68, tint: TintFrom::Logo, color: "#8fb6ff".into(), strength: 70, fill: false }
    }
}

pub const LOGO_RANGE: std::ops::RangeInclusive<u8> = 40..=88;

impl Look {
    /// Refuses what the page can't have sent.
    pub fn checked(self) -> Result<Self, String> {
        let fine = self.corners <= 100 && LOGO_RANGE.contains(&self.logo) && self.strength <= 100 && color(&self.color).is_some();
        if fine { Ok(self) } else { Err("Diese Einstellung für die Kacheln kennt NOVA nicht.".into()) }
    }

    /// On one line for NOVA's second process with administrator rights; `from_line` reads it.
    pub fn to_line(&self) -> String {
        let of = |list: &[String], value: String| list.iter().position(|v| *v == value).unwrap_or(0);
        let styles: Vec<String> = Style::ALL.iter().map(|s| format!("{s:?}")).collect();
        let tints: Vec<String> = TINTS.iter().map(|t| format!("{t:?}")).collect();
        let (style, tint) = (of(&styles, format!("{:?}", self.style)), of(&tints, format!("{:?}", self.tint)));
        format!("{style}.{}.{}.{tint}.{}.{}.{}", self.corners, self.logo, self.color.trim_start_matches('#'), self.strength, u8::from(self.fill))
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let parts: Vec<&str> = line.split('.').collect();
        let [style, corners, logo, tint, color, strength, fill] = parts[..] else { return None };
        let look = Self {
            style: *Style::ALL.get(style.parse::<usize>().ok()?)?,
            corners: corners.parse().ok()?,
            logo: logo.parse().ok()?,
            tint: *TINTS.get(tint.parse::<usize>().ok()?)?,
            color: format!("#{color}"),
            strength: strength.parse().ok()?,
            fill: fill == "1",
        };
        look.checked().ok()
    }
}

const TINTS: [TintFrom; 4] = [TintFrom::None, TintFrom::Logo, TintFrom::Accent, TintFrom::Wallpaper];

/// "#rrggbb" as numbers from 0 to 1.
pub fn color(hex: &str) -> Option<Color> {
    let digits = hex.strip_prefix('#').filter(|rest| rest.len() == 6 && rest.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).map(|v| f32::from(v) / 255.0).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

pub fn mix(a: Color, b: Color, share: f32) -> Color {
    let share = share.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share, a[2] + (b[2] - a[2]) * share]
}

pub fn luminance(c: Color) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The same color at another brightness, its hue and most of its strength kept.
pub fn at_brightness(c: Color, wanted: f32) -> Color {
    let now = luminance(c);
    if now > wanted {
        c.map(|v| v * wanted / now)
    } else {
        mix(c, [1.0; 3], (wanted - now) / (1.0 - now).max(0.01))
    }
}

pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far a point is from a shape's edge (inside: negative) and which way out is.
#[derive(Debug, Clone, Copy)]
pub struct Edge {
    pub distance: f32,
    pub out: (f32, f32),
}

/// A rectangle with soft corners, in pixels. The corners bend the way glass does on a phone:
/// no visible point where the straight side ends, and at the fullest a true circle.
#[derive(Debug, Clone, Copy)]
pub struct Rounded {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    bend: f32,
}

impl Rounded {
    /// `roundness` from 0 (nearly square) to 1 (the sides are half circles).
    pub fn new(left: f32, top: f32, width: f32, height: f32, roundness: f32) -> Self {
        let half = width.min(height) / 2.0;
        // A softer bend needs a larger radius to look as round as a plain one.
        let bend = 2.0 + 1.5 * (1.0 - roundness).powi(2) * smooth(0.0, 0.25, roundness);
        Self { left, top, width, height, radius: half * (0.12 + 0.88 * roundness), bend }
    }

    pub fn edge(&self, x: f32, y: f32) -> Edge {
        let (half_w, half_h) = (self.width / 2.0, self.height / 2.0);
        let (dx, dy) = (x - self.left - half_w, y - self.top - half_h);
        let (qx, qy) = (dx.abs() - half_w + self.radius, dy.abs() - half_h + self.radius);
        let (distance, nx, ny) = if qx > 0.0 && qy > 0.0 {
            let n = self.bend;
            let length = (qx.powf(n) + qy.powf(n)).powf(1.0 / n);
            let (gx, gy) = ((qx / length).powf(n - 1.0), (qy / length).powf(n - 1.0));
            let steep = (gx * gx + gy * gy).sqrt().max(1e-3);
            ((length - self.radius) / steep, gx / steep, gy / steep)
        } else if qx > qy {
            (qx - self.radius, 1.0, 0.0)
        } else {
            (qy - self.radius, 0.0, 1.0)
        };
        Edge { distance, out: (nx * dx.signum(), ny * dy.signum()) }
    }
}

/// A material in one color, ready to draw.
#[derive(Debug, Clone, Copy)]
pub struct Glass {
    pub style: Style,
    /// None: the glass keeps its own color.
    pub tint: Option<Color>,
    pub strength: f32,
}

impl Glass {
    /// The glass itself at `u`, `v` (0 to 1 across the shape); `deep` is the way to the nearest
    /// edge in the same measure, `grid` how many pixels the shape is wide.
    pub fn body(&self, u: f32, v: f32, deep: f32, grid: f32) -> Pixel {
        let k = if self.tint.is_some() { self.strength } else { 0.0 };
        let tint = self.tint.unwrap_or([0.5, 0.56, 0.68]);
        let mut px = Px([0.0; 4]);
        match self.style {
            Style::Fog => {
                px.over(mix(mix([0.20, 0.235, 0.30], tint, 0.22 * k), mix([0.035, 0.045, 0.075], tint, 0.16 * k), v), 0.62 + 0.21 * v);
                let far = ((u - 0.5) * (u - 0.5) * 1.15 + (v - 1.04) * (v - 1.04)).sqrt();
                px.over(at_brightness(tint, luminance(tint).max(0.34)), (1.0 - smooth(0.02, 0.86, far)) * 0.88 * k);
                px.over([1.0; 3], 0.20 * (1.0 - smooth(0.0, 0.52, v)));
            }
            Style::Clear => {
                px.over(mix([0.86, 0.91, 1.0], tint, 0.5 * k), 0.13 + 0.16 * k + 0.05 * v);
                // Thick glass gathers light along its edge.
                px.over(mix([1.0; 3], tint, 0.35 * k), 0.34 * (-deep / 0.055).exp() + 0.10 * (-deep / 0.16).exp());
                let curve = v + 0.20 * (u - 0.5) * (u - 0.5) * 4.0;
                px.over([1.0; 3], 0.24 * (1.0 - smooth(0.06, 0.50, curve)));
                px.over(mix([1.0; 3], tint, 0.6), 0.20 * smooth(0.72, 1.0, v));
            }
            Style::Milk => {
                px.over(mix(mix([1.0; 3], tint, 0.10 * k), mix([0.86, 0.895, 0.95], tint, 0.34 * k), v), 0.86 - 0.08 * v);
                let far = ((u - 0.5) * (u - 0.5) + (v - 1.05) * (v - 1.05)).sqrt();
                px.over(tint, (1.0 - smooth(0.0, 0.80, far)) * 0.42 * k);
                px.over([1.0; 3], 0.45 * (1.0 - smooth(0.0, 0.46, v)));
            }
            Style::Graphite => {
                px.over(mix(mix([0.245, 0.255, 0.275], tint, 0.16 * k), mix([0.085, 0.09, 0.10], tint, 0.12 * k), smooth(0.0, 1.0, v)), 0.965);
                let far = ((u - 0.5) * (u - 0.5) + (v + 0.08) * (v + 0.08)).sqrt();
                px.over([1.0; 3], 0.085 * (1.0 - smooth(0.0, 0.75, far)));
            }
            Style::Color => {
                // Deep enough for a logo in the same color to stand out, never muddy.
                let (top, bottom) = (at_brightness(tint, 0.36), at_brightness(tint, 0.15));
                let calm = mix([0.30, 0.32, 0.37], [0.12, 0.13, 0.16], v);
                px.over(mix(calm, mix(top, bottom, smooth(0.0, 1.0, v)), 0.25 + 0.75 * k), 0.93);
                let far = ((u - 0.5) * (u - 0.5) + (v - 1.10) * (v - 1.10)).sqrt();
                px.over(at_brightness(tint, 0.55), (1.0 - smooth(0.0, 0.72, far)) * 0.5 * k);
                px.over([1.0; 3], 0.17 * (1.0 - smooth(0.0, 0.50, v)));
            }
            Style::Kiln => {
                px.over(mix([0.075, 0.07, 0.068], [0.03, 0.028, 0.028], v), 0.95);
                let ember = if self.tint.is_some() { at_brightness(tint, luminance(tint).clamp(0.30, 0.52)) } else { [1.0, 0.42, 0.12] };
                let far = ((u - 0.98) * (u - 0.98) + (v - 1.02) * (v - 1.02)).sqrt();
                let glow = 1.0 - smooth(0.0, 0.86, far);
                px.over(ember, glow * (0.35 + 0.5 * self.strength));
                // Dots like on an old display, brighter where the ember lights them.
                let pitch = (grid / 17.0).max(3.0);
                if grid >= 56.0 {
                    let off = |t: f32| (t * grid / pitch).fract() - 0.5;
                    let dot = 1.0 - smooth(0.16, 0.16 + 1.1 / pitch, (off(u).powi(2) + off(v).powi(2)).sqrt());
                    px.over(mix([1.0; 3], ember, 0.5), dot * (0.055 + 0.30 * glow));
                }
            }
        }
        px.0
    }

    /// The lit rim: bright where the light falls on it from the upper left, and once more where
    /// it leaves the glass at the lower right.
    pub fn rim(&self, out: (f32, f32)) -> (Color, f32) {
        let toward = -(out.0 * 0.55 + out.1 * 0.835);
        let (lit, left) = (toward.max(0.0).powf(1.4), (-toward).max(0.0).powi(2));
        let (color, calm, high, low): (Color, f32, f32, f32) = match self.style {
            Style::Fog => ([1.0; 3], 0.16, 0.70, 0.26),
            Style::Clear => ([1.0; 3], 0.34, 0.62, 0.50),
            Style::Milk => ([1.0; 3], 0.55, 0.45, 0.10),
            Style::Graphite => ([1.0; 3], 0.07, 0.36, 0.04),
            Style::Color => ([1.0; 3], 0.16, 0.56, 0.16),
            Style::Kiln => (mix([1.0; 3], self.tint.unwrap_or([1.0, 0.55, 0.25]), 0.35 * left), 0.10, 0.26, 0.42),
        };
        (color, calm + high * lit + low * left)
    }

    /// How dark the shadow around and under things is on this glass.
    pub fn shadow(&self) -> f32 {
        if self.style.bright() { 0.24 } else { 0.44 }
    }
}

/// One pixel being put together.
struct Px(Pixel);

impl Px {
    fn over(&mut self, color: Color, alpha: f32) {
        let alpha = alpha.clamp(0.0, 1.0);
        for (channel, c) in self.0.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
            *channel = c * alpha + *channel * (1.0 - alpha);
        }
    }
}

/// A glass body in any shape, with its shadow around it. `edge` says where the shape ends, the
/// frame is what `u` and `v` run across. Returns how much of every pixel the shape covers.
pub fn paint(canvas: &mut Picture, glass: &Glass, frame: &Rounded, edge: impl Fn(f32, f32) -> Edge, shadow: f32) -> Vec<f32> {
    let size = canvas.size;
    let scale = size as f32;
    let rim = (scale * 0.0115).max(if size < 40 { 0.8 } else { 1.0 });
    let (drop, reach) = (scale * 0.022, scale * 0.052);
    let mut covered = vec![0.0f32; size * size];
    for (at, cover) in covered.iter_mut().enumerate() {
        let (x, y) = ((at % size) as f32 + 0.5, (at / size) as f32 + 0.5);
        let here = edge(x, y);
        let inside = (0.5 - here.distance).clamp(0.0, 1.0);
        *cover = inside;
        if inside < 1.0 && shadow > 0.0 {
            // Around the glass only: under it, it would darken what shows through.
            let away = (edge(x, y - drop).distance / reach).max(0.0);
            canvas.over(at, [0.0; 3], shadow * (-away * away * 1.6).exp() * smooth(1.9, 1.2, away) * (1.0 - inside));
        }
        if inside > 0.0 {
            let deep = (-here.distance).max(0.0);
            let mut px = Px(glass.body((x - frame.left) / frame.width, (y - frame.top) / frame.height, deep / frame.width, frame.width));
            let (color, strength) = glass.rim(here.out);
            px.over(color, strength * (1.0 - smooth(rim - 0.5, rim + 0.6, deep)));
            canvas.over_pixel(at, px.0, inside);
        }
    }
    covered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_survives_the_command_line_and_nothing_else_does() {
        let look = Look { style: Style::Kiln, corners: 100, logo: 72, tint: TintFrom::Wallpaper, color: "#12abEF".into(), strength: 5, fill: true };
        assert_eq!(Look::from_line(&look.to_line()), Some(look.clone()));
        assert_eq!(Look::from_line(&Look::default().to_line()), Some(Look::default()));
        for bad in ["", "9.1.60.1.aabbcc.5.0", "1.101.60.1.aabbcc.5.0", "1.1.30.1.aabbcc.5.0", "1.1.60.1.aabbcg.5.0", "1.1.60.1.aabbcc.5.0.x", "1.1.60.1.aabbcc.5", r"1.1.60.1.C:\x.5.0"] {
            assert_eq!(Look::from_line(bad), None, "{bad}");
        }
        assert!(Look { color: "rot".into(), ..look.clone() }.checked().is_err());
        assert!(Look { logo: 200, ..look }.checked().is_err());
    }

    #[test]
    fn the_edge_is_where_the_shape_ends() {
        for roundness in [0.0, 0.3, 0.5, 1.0] {
            let shape = Rounded::new(10.0, 10.0, 80.0, 80.0, roundness);
            assert!((shape.edge(50.0, 10.0).distance).abs() < 0.01);
            assert!((shape.edge(50.0, 50.0).distance + 40.0).abs() < 0.01);
            assert!((shape.edge(95.0, 50.0).distance - 5.0).abs() < 0.01);
            assert!(shape.edge(10.5, 10.5).distance > 0.0, "the corner is cut");
            assert_eq!(shape.edge(50.0, 12.0).out.1, -1.0);
        }
        // Fully round: a circle.
        let circle = Rounded::new(0.0, 0.0, 100.0, 100.0, 1.0);
        for turn in 0..16 {
            let angle = turn as f32 * 0.39;
            let edge = circle.edge(50.0 + 50.0 * angle.cos(), 50.0 + 50.0 * angle.sin());
            assert!(edge.distance.abs() < 0.05, "{angle}: {edge:?}");
        }
    }

    #[test]
    fn brightness_keeps_the_hue() {
        let deep = at_brightness([1.0, 0.5, 0.0], 0.2);
        assert!((luminance(deep) - 0.2).abs() < 0.01 && deep[0] > deep[1] && deep[1] > deep[2]);
        let light = at_brightness([0.0, 0.0, 0.4], 0.5);
        assert!((luminance(light) - 0.5).abs() < 0.02 && light[2] > light[0]);
    }
}
