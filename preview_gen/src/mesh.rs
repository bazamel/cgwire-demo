//! A tiny polygon renderer for asset previews: procedural low-poly meshes,
//! a bone hierarchy for rig poses, perspective projection, back-face
//! culling and painter's-algorithm sorting. Every face ends up as a 2D
//! vector polygon on the canvas — no rasteriser of our own.

use std::cmp::Ordering;

use crate::gfx::*;

pub type V3 = [f32; 3];

pub fn v(x: f32, y: f32, z: f32) -> V3 {
    [x, y, z]
}
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mulv(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
pub fn norm(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-9 { [0.0, 0.0, 0.0] } else { mulv(a, 1.0 / l) }
}

// ── Geometry ─────────────────────────────────────────────────────────────────
pub type Geo = (Vec<V3>, Vec<Vec<u32>>);

/// Newell's method: robust polygon normal, fine with degenerate quads.
fn newell(verts: &[V3], f: &[u32]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..f.len() {
        let a = verts[f[i] as usize];
        let b = verts[f[(i + 1) % f.len()] as usize];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

fn centroid(verts: &[V3], f: &[u32]) -> V3 {
    let s = f.iter().fold([0.0; 3], |acc, &i| add(acc, verts[i as usize]));
    mulv(s, 1.0 / f.len() as f32)
}

/// Make every face wind outward relative to `center` (closed convex-ish
/// primitives), so back-face culling works without hand-checking winding.
fn orient(g: &mut Geo, center: V3) {
    let (verts, faces) = g;
    for f in faces.iter_mut() {
        let n = newell(verts, f);
        if dot(n, sub(centroid(verts, f), center)) < 0.0 {
            f.reverse();
        }
    }
}

pub fn ellipsoid(c: V3, r: V3, seg: usize, rings: usize) -> Geo {
    let mut verts = Vec::new();
    for j in 0..=rings {
        let phi = PI * j as f32 / rings as f32;
        for i in 0..seg {
            let th = TAU * i as f32 / seg as f32;
            verts.push([c[0] + r[0] * phi.sin() * th.cos(), c[1] + r[1] * phi.cos(), c[2] + r[2] * phi.sin() * th.sin()]);
        }
    }
    let mut faces = Vec::new();
    for j in 0..rings {
        for i in 0..seg {
            let (a, b) = (j * seg + i, j * seg + (i + 1) % seg);
            let (cc, d) = ((j + 1) * seg + (i + 1) % seg, (j + 1) * seg + i);
            faces.push(vec![a as u32, b as u32, cc as u32, d as u32]);
        }
    }
    let mut g = (verts, faces);
    orient(&mut g, c);
    g
}

pub fn sphere(c: V3, r: f32) -> Geo {
    ellipsoid(c, [r, r, r], 12, 8)
}

/// Tapered capped cylinder from `a` to `b` (a cone when `r1` is 0).
pub fn tube(a: V3, b: V3, r0: f32, r1: f32, seg: usize) -> Geo {
    let d = norm(sub(b, a));
    let helper = if d[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = norm(cross(d, helper));
    let w = cross(d, u);
    let mut verts = Vec::new();
    for (p, r) in [(a, r0), (b, r1)] {
        for i in 0..seg {
            let th = TAU * i as f32 / seg as f32;
            verts.push(add(p, add(mulv(u, th.cos() * r), mulv(w, th.sin() * r))));
        }
    }
    verts.push(a);
    verts.push(b);
    let s = seg as u32;
    let mut faces = Vec::new();
    for i in 0..s {
        let j = (i + 1) % s;
        faces.push(vec![i, j, s + j, s + i]);
        faces.push(vec![2 * s, j, i]);
        if r1 > 1e-4 {
            faces.push(vec![2 * s + 1, s + i, s + j]);
        }
    }
    let mut g = (verts, faces);
    orient(&mut g, mulv(add(a, b), 0.5));
    g
}

pub fn cuboid(c: V3, s: V3) -> Geo {
    let h = mulv(s, 0.5);
    let verts: Vec<V3> = (0..8)
        .map(|i| {
            [
                c[0] + if i & 1 == 0 { -h[0] } else { h[0] },
                c[1] + if i & 2 == 0 { -h[1] } else { h[1] },
                c[2] + if i & 4 == 0 { -h[2] } else { h[2] },
            ]
        })
        .collect();
    let faces = vec![
        vec![0, 1, 3, 2],
        vec![4, 6, 7, 5],
        vec![0, 4, 5, 1],
        vec![2, 3, 7, 6],
        vec![0, 2, 6, 4],
        vec![1, 5, 7, 3],
    ];
    let mut g = (verts, faces);
    orient(&mut g, c);
    g
}

/// Height-field patch centred on the origin, faces wound upward.
pub fn terrain(size: f32, n: usize, h: impl Fn(f32, f32) -> f32) -> Geo {
    let mut verts = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let x = (i as f32 / n as f32 - 0.5) * size;
            let z = (j as f32 / n as f32 - 0.5) * size;
            verts.push([x, h(x, z), z]);
        }
    }
    let row = (n + 1) as u32;
    let mut faces = Vec::new();
    for j in 0..n as u32 {
        for i in 0..n as u32 {
            faces.push(vec![j * row + i, j * row + i + 1, (j + 1) * row + i + 1, (j + 1) * row + i]);
        }
    }
    let mut g = (verts, faces);
    orient(&mut g, [0.0, -1000.0, 0.0]);
    g
}

pub fn jitter(mut g: Geo, amt: f32, r: &mut Rng) -> Geo {
    for p in g.0.iter_mut() {
        for c in p.iter_mut() {
            *c += r.range(-amt, amt);
        }
    }
    g
}

// ── Model, bones, pose ──────────────────────────────────────────────────────
#[derive(Clone)]
pub struct Part {
    pub verts: Vec<V3>,
    pub faces: Vec<Vec<u32>>,
    pub color: Rgb,
    pub gloss: f32,
    pub bone: usize,
}

#[derive(Clone)]
pub struct Bone {
    pub name: &'static str,
    pub head: V3,
    pub tail: V3,
    pub parent: Option<usize>,
    pub axis: V3,
    pub amp: f32,
    pub freq: f32,
    pub phase: f32,
    pub spin: f32,
    pub side: i8,
    pub ctrl: f32,
}

impl Bone {
    pub fn new(name: &'static str, head: V3, tail: V3, parent: Option<usize>) -> Self {
        Bone { name, head, tail, parent, axis: [0.0, 0.0, 1.0], amp: 0.0, freq: 0.5, phase: 0.0, spin: 0.0, side: 0, ctrl: 0.0 }
    }
    /// Oscillate `amp` degrees about `axis` (Hz; 0.5 = one swing per 2s preview).
    pub fn swing(mut self, axis: V3, amp: f32, freq: f32, phase: f32) -> Self {
        self.axis = norm(axis);
        self.amp = amp;
        self.freq = freq;
        self.phase = phase;
        self
    }
    /// Continuous rotation, radians per second.
    pub fn spin(mut self, axis: V3, rate: f32) -> Self {
        self.axis = norm(axis);
        self.spin = rate;
        self
    }
    pub fn side(mut self, s: i8) -> Self {
        self.side = s;
        self
    }
    pub fn ctrl(mut self, r: f32) -> Self {
        self.ctrl = r;
        self
    }
}

pub struct Model {
    pub parts: Vec<Part>,
    pub bones: Vec<Bone>,
    pub center: V3,
    pub radius: f32,
}

impl Model {
    pub fn vert_count(&self) -> usize {
        self.parts.iter().map(|p| p.verts.len()).sum()
    }
    pub fn face_count(&self) -> usize {
        self.parts.iter().map(|p| p.faces.len()).sum()
    }
}

/// Builder: bone 0 is always the root.
pub struct Builder {
    pub parts: Vec<Part>,
    pub bones: Vec<Bone>,
}

impl Builder {
    pub fn new() -> Self {
        Builder { parts: Vec::new(), bones: vec![Bone::new("ROOT", [0.0, 0.0, 0.0], [0.0, 0.3, 0.0], None).ctrl(0.6)] }
    }
    pub fn bone(&mut self, b: Bone) -> usize {
        self.bones.push(b);
        self.bones.len() - 1
    }
    pub fn part(&mut self, g: Geo, color: Rgb, gloss: f32, bone: usize) {
        self.parts.push(Part { verts: g.0, faces: g.1, color, gloss, bone });
    }
    pub fn finish(self) -> Model {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in self.parts.iter().flat_map(|p| p.verts.iter()) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let center = mulv(add(lo, hi), 0.5);
        let radius = self
            .parts
            .iter()
            .flat_map(|p| p.verts.iter())
            .map(|&p| len(sub(p, center)))
            .fold(0.1, f32::max);
        Model { parts: self.parts, bones: self.bones, center, radius }
    }
}

#[derive(Clone, Copy)]
pub struct Affine {
    m: [[f32; 3]; 3],
    t: V3,
}

impl Affine {
    pub fn apply(&self, p: V3) -> V3 {
        let m = &self.m;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + self.t[0],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + self.t[1],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + self.t[2],
        ]
    }
    fn linear(&self, p: V3) -> V3 {
        let m = &self.m;
        [
            m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2],
            m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2],
            m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2],
        ]
    }
    /// Rotation by `ang` radians about `axis` through `pivot` (Rodrigues).
    fn about(axis: V3, ang: f32, pivot: V3) -> Affine {
        let k = norm(axis);
        let (s, c) = ang.sin_cos();
        let t = 1.0 - c;
        let m = [
            [c + k[0] * k[0] * t, k[0] * k[1] * t - k[2] * s, k[0] * k[2] * t + k[1] * s],
            [k[1] * k[0] * t + k[2] * s, c + k[1] * k[1] * t, k[1] * k[2] * t - k[0] * s],
            [k[2] * k[0] * t - k[1] * s, k[2] * k[1] * t + k[0] * s, c + k[2] * k[2] * t],
        ];
        let r = Affine { m, t: [0.0; 3] };
        Affine { m, t: sub(pivot, r.linear(pivot)) }
    }
    /// self ∘ other
    fn then(&self, other: &Affine) -> Affine {
        let mut m = [[0.0; 3]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| self.m[i][k] * other.m[k][j]).sum();
            }
        }
        Affine { m, t: add(self.linear(other.t), self.t) }
    }
}

/// World transform of every bone at time `t` (parents precede children).
pub fn pose(model: &Model, t: f32) -> Vec<Affine> {
    let mut out: Vec<Affine> = Vec::with_capacity(model.bones.len());
    for b in &model.bones {
        let ang = if b.spin != 0.0 { b.spin * t } else { b.amp.to_radians() * (TAU * b.freq * t + b.phase).sin() };
        let local = Affine::about(b.axis, ang, b.head);
        let world = match b.parent {
            Some(p) => out[p].then(&local),
            None => local,
        };
        out.push(world);
    }
    out
}

// ── Camera & projection ─────────────────────────────────────────────────────
#[derive(Clone, Copy)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub focal: f32,
    pub cx: f32,
    pub cy: f32,
    pub target: V3,
}

impl View {
    /// Frame `model` so it is roughly `px` tall around screen point (cx, cy).
    pub fn fit(model: &Model, cx: f32, cy: f32, px: f32, yaw: f32, pitch: f32) -> View {
        let dist = model.radius * 4.0;
        View { yaw, pitch, dist, focal: px * dist / (2.0 * model.radius), cx, cy, target: model.center }
    }
    pub fn rotate(&self, q: V3) -> V3 {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let x = q[0] * cy + q[2] * sy;
        let z = -q[0] * sy + q[2] * cy;
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        [x, q[1] * cp - z * sp, q[1] * sp + z * cp]
    }
    pub fn to_cam(&self, p: V3) -> V3 {
        let r = self.rotate(sub(p, self.target));
        [r[0], r[1], r[2] - self.dist]
    }
    pub fn project(&self, c: V3) -> (f32, f32) {
        let d = (-c[2]).max(0.01);
        (self.cx + self.focal * c[0] / d, self.cy - self.focal * c[1] / d)
    }
    pub fn screen(&self, p: V3) -> (f32, f32) {
        self.project(self.to_cam(p))
    }
}

pub struct Face2 {
    pub pts: Vec<(f32, f32)>,
    depth: f32,
    n: V3,
    c: V3,
    pub color: Rgb,
    gloss: f32,
}

/// Visible faces in camera space, sorted far → near.
pub fn gather(model: &Model, view: &View, posed: Option<&[Affine]>) -> Vec<Face2> {
    let mut out = Vec::new();
    for part in &model.parts {
        let cam: Vec<V3> = part
            .verts
            .iter()
            .map(|&p| {
                let p = posed.map_or(p, |ps| ps[part.bone].apply(p));
                view.to_cam(p)
            })
            .collect();
        for f in &part.faces {
            let n = newell(&cam, f);
            if len(n) < 1e-9 {
                continue;
            }
            let n = norm(n);
            let c = centroid(&cam, f);
            if c[2] > -0.05 || dot(n, mulv(c, -1.0)) <= 0.0 {
                continue;
            }
            let pts = f.iter().map(|&i| view.project(cam[i as usize])).collect();
            out.push(Face2 { pts, depth: -c[2], n, c, color: part.color, gloss: part.gloss });
        }
    }
    out.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(Ordering::Equal));
    out
}

// ── Shading ──────────────────────────────────────────────────────────────────
pub fn light_dir() -> V3 {
    norm([-0.5, 0.7, 0.55])
}

#[derive(Clone, Copy)]
pub enum Shade {
    /// Viewport clay (modeling).
    Clay,
    /// Lambert + Blinn spec + rim under a studio rig (lookdev).
    Look,
    /// Three-tone cel paint blended toward paper by `amount` (concept).
    Cel { paper: Rgb, amount: f32 },
    /// Cool desaturated clay so bones read on top (rigging).
    Rig,
}

pub fn shade(f: &Face2, mode: Shade) -> Rgb {
    let l = light_dir();
    let lam = dot(f.n, l).max(0.0);
    match mode {
        Shade::Clay => Rgb::grey(0.16 + 0.62 * lam).mul(Rgb::new(0.97, 0.98, 1.0)),
        Shade::Rig => Rgb::new(0.55, 0.58, 0.63).scale(0.45 + 0.55 * lam),
        Shade::Look => {
            let vdir = norm(mulv(f.c, -1.0));
            let h = norm(add(l, vdir));
            let spec = f.gloss * dot(f.n, h).max(0.0).powf(40.0);
            let rim = (1.0 - dot(f.n, vdir).max(0.0)).powi(3) * 0.35;
            let sky = Rgb::new(0.30, 0.33, 0.40).scale(0.55 + 0.45 * f.n[1]);
            let key = Rgb::new(1.0, 0.96, 0.9).scale(lam);
            f.color.mul(key.add(sky)).add(Rgb::grey(spec)).add(Rgb::new(0.55, 0.7, 1.0).scale(rim))
        }
        Shade::Cel { paper, amount } => {
            let tone = if lam > 0.55 { 1.0 } else if lam > 0.22 { 0.8 } else { 0.62 };
            paper.lerp(f.color.scale(tone), amount)
        }
    }
}

/// Fill faces (with a hairline seam pass so neighbours don't show AA cracks),
/// optional wireframe on top, optional silhouette outline underneath.
pub fn draw_faces(cv: &mut Canvas, faces: &[Face2], mode: Shade, wire: Option<(f32, Rgb, f32)>, outline: Option<(f32, Rgb)>) {
    if let Some((w, c)) = outline {
        for f in faces {
            cv.stroke_opt(poly(&f.pts, true), w, c, 1.0);
        }
    }
    for f in faces {
        let Some(p) = poly(&f.pts, true) else { continue };
        let col = shade(f, mode);
        cv.fill(&p, col, 1.0);
        cv.stroke(&p, 0.9, col, 1.0);
        if let Some((w, c, a)) = wire {
            cv.stroke(&p, w, c, a);
        }
    }
}
