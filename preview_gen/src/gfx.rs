//! Drawing layer shared by every preview kind.
//!
//! Everything is drawn on a fixed 1920x1080 *virtual* canvas; `Canvas`
//! scales it to the output resolution, so scene code never cares whether it
//! renders 720p or 1080p. Also holds colour, easing, hashing and the
//! per-pixel post-processing used by compositing / grading previews.

use std::rc::Rc;

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path,
    PathBuilder, Pixmap, Point, RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};

pub const VW: f32 = 1920.0;
pub const VH: f32 = 1080.0;
pub const PI: f32 = std::f32::consts::PI;
pub const TAU: f32 = std::f32::consts::TAU;

// ── Maths ────────────────────────────────────────────────────────────────────
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
pub fn remap(x: f32, a: f32, b: f32) -> f32 {
    clamp01((x - a) / (b - a))
}
pub fn smooth(t: f32) -> f32 {
    let t = clamp01(t);
    t * t * (3.0 - 2.0 * t)
}
pub fn ease(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

// ── Hashing / RNG (deterministic, seed-driven) ───────────────────────────────
pub fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
pub fn hash2(a: u64, b: u64) -> u64 {
    mix64(a ^ mix64(b))
}
pub fn hash_str(seed: u64, s: &str) -> u64 {
    s.bytes().fold(mix64(seed), |h, c| mix64(h ^ c as u64))
}
pub fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}
pub fn hashf(a: u64, b: u64) -> f32 {
    unit(hash2(a, b))
}

#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(mix64(seed))
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix64(self.0)
    }
    pub fn f(&mut self) -> f32 {
        unit(self.next())
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        lerp(a, b, self.f())
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

// ── Colour ───────────────────────────────────────────────────────────────────
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Rgb {
    pub const BLACK: Rgb = Rgb::new(0.0, 0.0, 0.0);
    pub const WHITE: Rgb = Rgb::new(1.0, 1.0, 1.0);

    pub const fn new(r: f32, g: f32, b: f32) -> Self {
        Rgb { r, g, b }
    }
    pub const fn hex(h: u32) -> Self {
        Rgb::new(
            ((h >> 16) & 0xff) as f32 / 255.0,
            ((h >> 8) & 0xff) as f32 / 255.0,
            (h & 0xff) as f32 / 255.0,
        )
    }
    pub fn grey(v: f32) -> Self {
        Rgb::new(v, v, v)
    }
    pub fn hsv(h: f32, s: f32, v: f32) -> Self {
        let h = h.rem_euclid(1.0) * 6.0;
        let i = h.floor();
        let f = h - i;
        let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
        let (r, g, b) = match i as i32 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        Rgb::new(r, g, b)
    }
    pub fn lerp(self, o: Rgb, t: f32) -> Rgb {
        Rgb::new(lerp(self.r, o.r, t), lerp(self.g, o.g, t), lerp(self.b, o.b, t))
    }
    pub fn scale(self, k: f32) -> Rgb {
        Rgb::new(self.r * k, self.g * k, self.b * k)
    }
    pub fn mul(self, o: Rgb) -> Rgb {
        Rgb::new(self.r * o.r, self.g * o.g, self.b * o.b)
    }
    pub fn add(self, o: Rgb) -> Rgb {
        Rgb::new(self.r + o.r, self.g + o.g, self.b + o.b)
    }
    pub fn luma(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }
    pub fn saturate(self, s: f32) -> Rgb {
        Rgb::grey(self.luma()).lerp(self, s)
    }
    pub fn color(self, a: f32) -> Color {
        Color::from_rgba(
            self.r.clamp(0.0, 1.0),
            self.g.clamp(0.0, 1.0),
            self.b.clamp(0.0, 1.0),
            a.clamp(0.0, 1.0),
        )
        .unwrap_or(Color::BLACK)
    }
    pub fn hex_string(self) -> String {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}", c(self.r), c(self.g), c(self.b))
    }
}

/// Primary colour correction: lift / gamma / gain per channel, then
/// contrast and saturation. Baked to per-channel LUTs before use.
#[derive(Clone, Copy, Debug)]
pub struct Grade {
    pub lift: Rgb,
    pub gamma: Rgb,
    pub gain: Rgb,
    pub contrast: f32,
    pub sat: f32,
}

impl Grade {
    pub fn lut(&self) -> GradeLut {
        let mut ch = [[0.0f32; 256]; 3];
        let pick = |c: Rgb, i: usize| [c.r, c.g, c.b][i];
        for (i, table) in ch.iter_mut().enumerate() {
            for (v, out) in table.iter_mut().enumerate() {
                let x = v as f32 / 255.0;
                let mut y = x * pick(self.gain, i) + pick(self.lift, i) * (1.0 - x);
                y = y.max(0.0).powf(1.0 / pick(self.gamma, i));
                *out = (y - 0.45) * self.contrast + 0.45;
            }
        }
        GradeLut { ch, sat: self.sat }
    }
}

pub struct GradeLut {
    ch: [[f32; 256]; 3],
    sat: f32,
}

impl GradeLut {
    pub fn apply(&self, c: &mut [f32; 3]) {
        let idx = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as usize;
        let (r, g, b) = (self.ch[0][idx(c[0])], self.ch[1][idx(c[1])], self.ch[2][idx(c[2])]);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        c[0] = l + (r - l) * self.sat;
        c[1] = l + (g - l) * self.sat;
        c[2] = l + (b - l) * self.sat;
    }
}

// ── Paths ────────────────────────────────────────────────────────────────────
pub fn poly(pts: &[(f32, f32)], close: bool) -> Option<Path> {
    let (first, rest) = pts.split_first()?;
    let mut pb = PathBuilder::new();
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    if close {
        pb.close();
    }
    pb.finish()
}

pub fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect)
}

pub fn circle_path(cx: f32, cy: f32, r: f32) -> Option<Path> {
    PathBuilder::from_circle(cx, cy, r.max(0.01))
}

pub fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32, rot_deg: f32) -> Option<Path> {
    let p = PathBuilder::from_oval(Rect::from_xywh(-rx, -ry, 2.0 * rx, 2.0 * ry)?)?;
    p.transform(Transform::from_rotate(rot_deg).post_translate(cx, cy))
}

pub fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

// ── Canvas ───────────────────────────────────────────────────────────────────
pub struct Canvas {
    pub pm: Pixmap,
    base: Transform,
    tf: Transform,
    clip: Option<Rc<Mask>>,
    stack: Vec<(Transform, Option<Rc<Mask>>)>,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        let pm = Pixmap::new(w, h).expect("invalid output size");
        let base = Transform::from_scale(w as f32 / VW, h as f32 / VH);
        Canvas { pm, base, tf: Transform::identity(), clip: None, stack: Vec::new() }
    }

    pub fn reset(&mut self) {
        self.tf = Transform::identity();
        self.clip = None;
        self.stack.clear();
    }

    pub fn clear(&mut self, c: Rgb) {
        self.pm.fill(c.color(1.0));
    }

    // transform stack
    pub fn save(&mut self) {
        self.stack.push((self.tf, self.clip.clone()));
    }
    pub fn restore(&mut self) {
        if let Some((t, c)) = self.stack.pop() {
            self.tf = t;
            self.clip = c;
        }
    }
    pub fn translate(&mut self, x: f32, y: f32) {
        self.tf = self.tf.pre_translate(x, y);
    }
    pub fn scale(&mut self, sx: f32, sy: f32) {
        self.tf = self.tf.pre_scale(sx, sy);
    }
    pub fn rotate(&mut self, deg: f32) {
        self.tf = self.tf.pre_concat(Transform::from_rotate(deg));
    }
    pub fn concat(&mut self, t: Transform) {
        self.tf = self.tf.pre_concat(t);
    }
    fn full(&self) -> Transform {
        self.base.pre_concat(self.tf)
    }

    /// Clip subsequent drawing to a rect (in current coordinates). Replaces
    /// any clip already active; `restore()` brings the previous one back.
    pub fn clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let Some(mut mask) = Mask::new(self.pm.width(), self.pm.height()) else { return };
        if let Some(path) = rect_path(x, y, w, h) {
            mask.fill_path(&path, FillRule::Winding, true, self.full());
        }
        self.clip = Some(Rc::new(mask));
    }

    /// Pixel bounds (x0, y0, x1, y1) of a rect in current coordinates.
    pub fn device_rect(&self, x: f32, y: f32, w: f32, h: f32) -> (usize, usize, usize, usize) {
        let mut pts = [
            Point::from_xy(x, y),
            Point::from_xy(x + w, y),
            Point::from_xy(x, y + h),
            Point::from_xy(x + w, y + h),
        ];
        self.full().map_points(&mut pts);
        let (pw, ph) = (self.pm.width() as f32, self.pm.height() as f32);
        let x0 = pts.iter().map(|p| p.x).fold(f32::MAX, f32::min).clamp(0.0, pw);
        let x1 = pts.iter().map(|p| p.x).fold(f32::MIN, f32::max).clamp(0.0, pw);
        let y0 = pts.iter().map(|p| p.y).fold(f32::MAX, f32::min).clamp(0.0, ph);
        let y1 = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max).clamp(0.0, ph);
        (x0.round() as usize, y0.round() as usize, x1.round() as usize, y1.round() as usize)
    }

    // fills & strokes
    pub fn fill_shader(&mut self, path: &Path, shader: Shader) {
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        let t = self.full();
        self.pm.fill_path(path, &paint, FillRule::Winding, t, self.clip.as_deref());
    }

    pub fn fill(&mut self, path: &Path, c: Rgb, a: f32) {
        self.fill_shader(path, Shader::SolidColor(c.color(a)));
    }

    pub fn stroke(&mut self, path: &Path, width: f32, c: Rgb, a: f32) {
        let paint = Paint { shader: Shader::SolidColor(c.color(a)), anti_alias: true, ..Paint::default() };
        let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        let t = self.full();
        self.pm.stroke_path(path, &paint, &stroke, t, self.clip.as_deref());
    }

    pub fn fill_linear_stops(&mut self, path: &Path, p0: (f32, f32), p1: (f32, f32), stops: &[(f32, Rgb, f32)]) {
        let gs = stops.iter().map(|(p, c, a)| GradientStop::new(*p, c.color(*a))).collect();
        match LinearGradient::new(
            Point::from_xy(p0.0, p0.1),
            Point::from_xy(p1.0, p1.1),
            gs,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            Some(shader) => self.fill_shader(path, shader),
            None => self.fill(path, stops[0].1, stops[0].2),
        }
    }

    pub fn fill_linear(&mut self, path: &Path, p0: (f32, f32), c0: Rgb, p1: (f32, f32), c1: Rgb, a: f32) {
        self.fill_linear_stops(path, p0, p1, &[(0.0, c0, a), (1.0, c1, a)]);
    }

    pub fn fill_radial(&mut self, path: &Path, c: (f32, f32), r: f32, stops: &[(f32, Rgb, f32)]) {
        let gs = stops.iter().map(|(p, col, a)| GradientStop::new(*p, col.color(*a))).collect();
        let pt = Point::from_xy(c.0, c.1);
        match RadialGradient::new(pt, pt, r.max(0.01), gs, SpreadMode::Pad, Transform::identity()) {
            Some(shader) => self.fill_shader(path, shader),
            None => self.fill(path, stops[0].1, stops[0].2),
        }
    }

    // shape shortcuts
    pub fn fill_opt(&mut self, p: Option<Path>, c: Rgb, a: f32) {
        if let Some(p) = p {
            self.fill(&p, c, a);
        }
    }
    pub fn stroke_opt(&mut self, p: Option<Path>, w: f32, c: Rgb, a: f32) {
        if let Some(p) = p {
            self.stroke(&p, w, c, a);
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb, a: f32) {
        self.fill_opt(rect_path(x, y, w, h), c, a);
    }
    pub fn rect_vgrad(&mut self, x: f32, y: f32, w: f32, h: f32, c0: Rgb, c1: Rgb) {
        self.vgrad_strips(x, y, w, h, y, y + h, &[(0.0, c0), (1.0, c1)]);
    }

    /// Opaque vertical gradient over a rect, drawn as overlapping solid
    /// strips: several times cheaper than a gradient shader on full-frame
    /// backgrounds, and the 2-3 code-value steps vanish in the encode.
    /// The gradient runs from `g0` to `g1` (y), clamped outside.
    pub fn vgrad_strips(&mut self, x: f32, y: f32, w: f32, h: f32, g0: f32, g1: f32, stops: &[(f32, Rgb)]) {
        let n = 96;
        let sh = h / n as f32;
        let eval = |t: f32| -> Rgb {
            let t = clamp01(t);
            for pair in stops.windows(2) {
                let ((p0, c0), (p1, c1)) = (pair[0], pair[1]);
                if t <= p1 {
                    return c0.lerp(c1, remap(t, p0, p1));
                }
            }
            stops.last().map(|s| s.1).unwrap_or(Rgb::BLACK)
        };
        for i in 0..n {
            let sy = y + i as f32 * sh;
            let c = eval((sy + sh * 0.5 - g0) / (g1 - g0).max(1e-3));
            let extra = if i + 1 < n { 2.0 } else { 0.0 };
            self.rect(x, sy, w, sh + extra, c, 1.0);
        }
    }
    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, a: f32) {
        self.fill_opt(rrect_path(x, y, w, h, r), c, a);
    }
    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, lw: f32, c: Rgb, a: f32) {
        self.stroke_opt(rect_path(x, y, w, h), lw, c, a);
    }
    pub fn stroke_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, lw: f32, c: Rgb, a: f32) {
        self.stroke_opt(rrect_path(x, y, w, h, r), lw, c, a);
    }
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, a: f32) {
        self.fill_opt(circle_path(cx, cy, r), c, a);
    }
    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, lw: f32, c: Rgb, a: f32) {
        self.stroke_opt(circle_path(cx, cy, r), lw, c, a);
    }
    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, c: Rgb, a: f32) {
        self.fill_opt(ellipse_path(cx, cy, rx, ry, rot), c, a);
    }
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Rgb, a: f32) {
        self.stroke_opt(poly(&[(x0, y0), (x1, y1)], false), w, c, a);
    }
    pub fn polyline(&mut self, pts: &[(f32, f32)], w: f32, c: Rgb, a: f32) {
        self.stroke_opt(poly(pts, false), w, c, a);
    }
    pub fn polygon(&mut self, pts: &[(f32, f32)], c: Rgb, a: f32) {
        self.fill_opt(poly(pts, true), c, a);
    }
    /// Soft radial glow, opaque-ish centre fading to nothing at `r`.
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, a: f32) {
        if let Some(p) = circle_path(cx, cy, r) {
            self.fill_radial(&p, (cx, cy), r, &[(0.0, c, a), (0.35, c, a * 0.45), (1.0, c, 0.0)]);
        }
    }
    pub fn arrow(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: Rgb, alpha: f32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (ux, uy) = (dx / len, dy / len);
        let head = (w * 4.5).min(len * 0.45);
        self.line(a.0, a.1, b.0, b.1, w, c, alpha);
        self.polyline(
            &[
                (b.0 - ux * head - uy * head * 0.6, b.1 - uy * head + ux * head * 0.6),
                b,
                (b.0 - ux * head + uy * head * 0.6, b.1 - uy * head - ux * head * 0.6),
            ],
            w,
            c,
            alpha,
        );
    }

    // ── direct pixel access (post-processing, scopes) ──────────────────────
    /// Run `f(x, y, nx, ny, rgb)` on every pixel of a device rect; `nx/ny`
    /// are 0..1 across the rect. Assumes an opaque frame (straight == premul).
    pub fn map_pixels(
        &mut self,
        rect: (usize, usize, usize, usize),
        mut f: impl FnMut(usize, usize, f32, f32, &mut [f32; 3]),
    ) {
        let (x0, y0, x1, y1) = rect;
        let w = self.pm.width() as usize;
        let rw = (x1.saturating_sub(x0)).max(1) as f32;
        let rh = (y1.saturating_sub(y0)).max(1) as f32;
        let data = self.pm.data_mut();
        for y in y0..y1 {
            let ny = (y - y0) as f32 / rh;
            for x in x0..x1 {
                let i = (y * w + x) * 4;
                let mut c = [data[i] as f32 / 255.0, data[i + 1] as f32 / 255.0, data[i + 2] as f32 / 255.0];
                f(x, y, (x - x0) as f32 / rw, ny, &mut c);
                data[i] = (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                data[i + 1] = (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                data[i + 2] = (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                data[i + 3] = 255;
            }
        }
    }
}
