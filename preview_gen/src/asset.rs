//! Asset previews: Concept → Modeling → Shading → Rigging.
//!
//! Each asset is one procedural low-poly model (character, environment,
//! prop or FX element). The same model is shown as a painted concept
//! sheet, a wireframe clay turntable, a lookdev turntable and a posed rig,
//! so an asset's versions match each other.

use crate::gfx::*;
use crate::mesh::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AssetKind {
    Character,
    Environment,
    Prop,
    Fx,
}

/// Kind order used by `--assets N`: asset i is KIND_CYCLE[i % 4].
pub const KIND_CYCLE: [AssetKind; 4] = [AssetKind::Character, AssetKind::Environment, AssetKind::Prop, AssetKind::Fx];

impl AssetKind {
    pub fn parse(s: &str) -> Option<AssetKind> {
        match s.trim().to_lowercase().as_str() {
            "character" | "characters" | "char" => Some(AssetKind::Character),
            "environment" | "environments" | "env" => Some(AssetKind::Environment),
            "prop" | "props" => Some(AssetKind::Prop),
            "fx" => Some(AssetKind::Fx),
            _ => None,
        }
    }
    /// Key written to the manifest; build.py maps asset types onto these.
    pub fn key(self) -> &'static str {
        match self {
            AssetKind::Character => "character",
            AssetKind::Environment => "environment",
            AssetKind::Prop => "prop",
            AssetKind::Fx => "fx",
        }
    }
    fn tag(self) -> &'static str {
        match self {
            AssetKind::Character => "CHAR",
            AssetKind::Environment => "ENV",
            AssetKind::Prop => "PROP",
            AssetKind::Fx => "FX",
        }
    }
    fn title(self) -> &'static str {
        match self {
            AssetKind::Character => "CHARACTER",
            AssetKind::Environment => "ENVIRONMENT",
            AssetKind::Prop => "PROP",
            AssetKind::Fx => "FX ELEMENT",
        }
    }
    fn variants(self) -> usize {
        match self {
            AssetKind::Character => 2,
            AssetKind::Environment => 3,
            AssetKind::Prop => 4,
            AssetKind::Fx => 2,
        }
    }
}

pub struct AssetCtx {
    pub kind: AssetKind,
    pub label: String,
    pub project: String,
    model: Model,
    version: u32,
    seed: u64,
}

impl AssetCtx {
    /// `index` is the asset's position in the whole list (seeds it), `nth`
    /// its position among assets of the same kind (picks model + label).
    pub fn new(global_seed: u64, index: usize, kind: AssetKind, nth: usize, project: &str) -> Self {
        let variant = nth % kind.variants();
        let seed = hash2(global_seed ^ 0xA55E7, index as u64);
        let mut r = Rng::new(seed);
        let model = match (kind, variant) {
            (AssetKind::Character, 0) => quadruped(&mut r),
            (AssetKind::Character, _) => bird(&mut r),
            (AssetKind::Environment, 0) => hill(&mut r),
            (AssetKind::Environment, 1) => mine(&mut r),
            (AssetKind::Environment, _) => pond(&mut r),
            (AssetKind::Prop, 0) => cart(&mut r),
            (AssetKind::Prop, 1) => flower(&mut r),
            (AssetKind::Prop, 2) => barrel(&mut r),
            (AssetKind::Prop, _) => bush(&mut r),
            (AssetKind::Fx, 0) => smoke(&mut r),
            (AssetKind::Fx, _) => wind(&mut r),
        };
        AssetCtx {
            kind,
            label: format!("{}_{:02}", kind.tag(), nth + 1),
            project: project.to_uppercase(),
            model,
            version: 1 + (seed % 4) as u32,
            seed,
        }
    }

    // ── Concept: painted three-view sheet ──────────────────────────────────
    pub fn draw_concept(&self, cv: &mut Canvas, t: f32) {
        let paper = Rgb::hex(0xF3EEE4);
        let ink = Rgb::hex(0x2A2622);
        let blue = Rgb::hex(0x7FA7D9);
        cv.clear(paper);
        let zoom = 1.0 + 0.04 * smooth(t / 2.0);
        cv.save();
        cv.translate(960.0, 540.0);
        cv.scale(zoom, zoom);
        cv.translate(-960.0, -540.0);

        cv.text(&format!("{} {} - CONCEPT", self.kind.title(), &self.label[self.label.len() - 2..]), 90.0, 70.0, 34.0, ink, 0.9);
        cv.text(&format!("{} / ART DEPT / V{:03}", self.project, self.version), 92.0, 122.0, 18.0, ink, 0.55);

        let amount = lerp(0.4, 1.0, smooth(t / 1.4));
        let views = [(380.0, -90.0, "FRONT"), (960.0, 0.0, "SIDE"), (1540.0, -35.0, "3/4")];
        let ground_y = 800.0;
        cv.line(120.0, ground_y, 1800.0, ground_y, 1.5, blue, 0.5);
        for (cx, yaw, name) in views {
            let view = View::fit(&self.model, cx, 520.0, 480.0, yaw, 8.0);
            // construction: centre line + joint circles
            cv.line(cx, 230.0, cx, ground_y + 20.0, 1.2, blue, 0.4);
            for b in &self.model.bones {
                let (x, y) = view.screen(b.head);
                cv.stroke_circle(x, y, 16.0, 1.3, blue, 0.45);
            }
            let faces = gather(&self.model, &view, None);
            draw_faces(cv, &faces, Shade::Cel { paper, amount }, None, Some((7.0, ink)));
            cv.text_c(name, cx, ground_y + 40.0, 22.0, ink, 0.8);
        }

        // swatches of the part palette
        let mut swatches: Vec<Rgb> = Vec::new();
        for p in &self.model.parts {
            if !swatches.iter().any(|s| (s.r - p.color.r).abs() + (s.g - p.color.g).abs() + (s.b - p.color.b).abs() < 0.05) {
                swatches.push(p.color);
            }
        }
        for (i, c) in swatches.iter().take(7).enumerate() {
            let x = 110.0 + i as f32 * 170.0;
            cv.rrect(x, 905.0, 140.0, 70.0, 8.0, *c, 1.0);
            cv.stroke_rrect(x, 905.0, 140.0, 70.0, 8.0, 2.0, ink, 0.5);
            cv.text(&c.hex_string(), x, 990.0, 15.0, ink, 0.7);
        }
        cv.text("NOTES", 1380.0, 905.0, 18.0, ink, 0.8);
        for i in 0..3 {
            crate::font::greek(cv, 1380.0, 945.0 + i as f32 * 26.0, 420.0 - i as f32 * 90.0, hash2(self.seed, i), ink, 0.3);
        }

        // the artist's brush, mid-stroke on the 3/4 view
        let (bx, by) = (1540.0 + (t * 2.1).sin() * 120.0, 500.0 + (t * 3.3).cos() * 140.0);
        cv.stroke_circle(bx, by, 22.0, 2.0, ink, 0.6);
        cv.circle(bx, by, 3.0, ink, 0.6);
        cv.restore();
    }

    // ── Modeling: clay + wireframe turntable ───────────────────────────────
    pub fn draw_modeling(&self, cv: &mut Canvas, t: f32, frame_no: u32) {
        cv.rect_vgrad(0.0, 0.0, VW, VH, Rgb::hex(0x4A4D52), Rgb::hex(0x232528));
        let view = View::fit(&self.model, 960.0, 560.0, 640.0, -35.0 + 90.0 * t, 14.0);
        floor_grid(cv, &self.model, &view, Rgb::grey(0.75), 0.25);
        let faces = gather(&self.model, &view, None);
        draw_faces(cv, &faces, Shade::Clay, Some((1.0, Rgb::hex(0x0B1C2C), 0.55)), None);
        cv.label(&format!("MODELING  {}  V{:03}", self.label, self.version), 60.0, 40.0, 22.0, -1);
        cv.label(&format!("VERTS {}  FACES {}", self.model.vert_count(), self.model.face_count()), 60.0, 76.0, 18.0, -1);
        cv.label("PERSP", 1860.0, 40.0, 22.0, 1);
        cv.label(&format!("{frame_no:04}"), 1860.0, 1020.0, 22.0, 1);
        gizmo(cv, &view);
    }

    // ── Shading: lookdev turntable ─────────────────────────────────────────
    pub fn draw_shading(&self, cv: &mut Canvas, t: f32, frame_no: u32) {
        if let Some(p) = rect_path(0.0, 0.0, VW, VH) {
            cv.fill_radial(&p, (960.0, 430.0), 1150.0, &[(0.0, Rgb::hex(0x9A968F), 1.0), (1.0, Rgb::hex(0x2E2C2A), 1.0)]);
        }
        let view = View::fit(&self.model, 960.0, 560.0, 640.0, -35.0 + 90.0 * t, 12.0);
        // soft contact shadow
        for (k, a) in [(1.0, 0.18), (0.7, 0.2), (0.45, 0.2)] {
            let r = self.model.radius * 0.75 * k;
            let ring: Vec<(f32, f32)> = (0..32)
                .map(|i| {
                    let a = TAU * i as f32 / 32.0;
                    view.screen(v(self.model.center[0] + a.cos() * r, 0.0, self.model.center[2] + a.sin() * r))
                })
                .collect();
            cv.polygon(&ring, Rgb::BLACK, a);
        }
        let faces = gather(&self.model, &view, None);
        draw_faces(cv, &faces, Shade::Look, None, None);

        // reference balls + colour chart
        let (gx, gy, cx2) = (1640.0, 930.0, 1790.0);
        if let Some(p) = circle_path(gx, gy, 58.0) {
            cv.fill_radial(&p, (gx - 22.0, gy - 24.0), 90.0, &[(0.0, Rgb::grey(0.78), 1.0), (1.0, Rgb::grey(0.12), 1.0)]);
        }
        if let Some(p) = circle_path(cx2, gy, 58.0) {
            cv.fill_linear_stops(&p, (cx2, gy - 58.0), (cx2, gy + 58.0), &[(0.0, Rgb::hex(0xDCE6F0), 1.0), (0.46, Rgb::hex(0x8796A6), 1.0), (0.52, Rgb::hex(0x3B3631), 1.0), (1.0, Rgb::hex(0x14110F), 1.0)]);
            cv.circle(cx2 - 20.0, gy - 26.0, 8.0, Rgb::WHITE, 0.9);
        }
        const CHART: [u32; 24] = [
            0x735244, 0xC29682, 0x627A9D, 0x576C43, 0x8580B1, 0x67BDAA, 0xD67E2C, 0x505BA6, 0xC15A63, 0x5E3C6C, 0x9DBC40, 0xE0A32E,
            0x383D96, 0x469449, 0xAF363C, 0xE7C71F, 0xBB5695, 0x0885A1, 0xF3F3F2, 0xC8C8C8, 0xA0A0A0, 0x7A7A79, 0x555555, 0x343434,
        ];
        cv.rrect(50.0, 850.0, 6.0 * 44.0 + 14.0, 4.0 * 44.0 + 14.0, 6.0, Rgb::hex(0x1A1A1A), 1.0);
        for (i, c) in CHART.iter().enumerate() {
            let (col, row) = ((i % 6) as f32, (i / 6) as f32);
            cv.rect(60.0 + col * 44.0, 860.0 + row * 44.0, 38.0, 38.0, Rgb::hex(*c), 1.0);
        }
        cv.label(&format!("LOOKDEV  {}  V{:03}", self.label, self.version), 60.0, 40.0, 22.0, -1);
        cv.label("HDRI STUDIO_SOFTBOX  ACES", 60.0, 76.0, 18.0, -1);
        cv.label(&format!("{frame_no:04}"), 1860.0, 40.0, 22.0, 1);
    }

    // ── Rigging: posed clay with joints and controls ───────────────────────
    pub fn draw_rigging(&self, cv: &mut Canvas, t: f32, frame_no: u32) {
        cv.rect_vgrad(0.0, 0.0, VW, VH, Rgb::hex(0x2B2D31), Rgb::hex(0x1A1B1E));
        let view = View::fit(&self.model, 900.0, 560.0, 640.0, -30.0 + 22.0 * (PI * t).sin(), 12.0);
        floor_grid(cv, &self.model, &view, Rgb::grey(0.6), 0.18);
        let posed = pose(&self.model, t);
        let faces = gather(&self.model, &view, Some(&posed));
        draw_faces(cv, &faces, Shade::Rig, Some((0.6, Rgb::grey(0.15), 0.25)), None);

        let side_col = |s: i8| match s {
            1 => Rgb::hex(0x3FA9F5),
            -1 => Rgb::hex(0xF5503F),
            _ => Rgb::hex(0xF5D33F),
        };
        let mut ctrls = 0;
        for (i, b) in self.model.bones.iter().enumerate() {
            let m = &posed[i];
            let (h3, t3) = (m.apply(b.head), m.apply(b.tail));
            let (h, tl) = (view.screen(h3), view.screen(t3));
            let col = side_col(b.side);
            if b.ctrl > 0.0 {
                ctrls += 1;
                let d = norm(sub(t3, h3));
                let helper = if d[1].abs() < 0.9 { v(0.0, 1.0, 0.0) } else { v(1.0, 0.0, 0.0) };
                let u = norm(cross(d, helper));
                let w = cross(d, u);
                let r = b.ctrl * self.model.radius * 0.35;
                let ring: Vec<(f32, f32)> = (0..=28)
                    .map(|k| {
                        let a = TAU * k as f32 / 28.0;
                        view.screen(add(h3, add(mulv(u, a.cos() * r), mulv(w, a.sin() * r))))
                    })
                    .collect();
                cv.polyline(&ring, 3.0, col, 0.95);
            }
            let (dx, dy) = (tl.0 - h.0, tl.1 - h.1);
            let l = (dx * dx + dy * dy).sqrt();
            if l > 2.0 {
                let (px, py) = (-dy / l, dx / l);
                let wd = (l * 0.13).min(14.0);
                let m0 = (h.0 + dx * 0.18, h.1 + dy * 0.18);
                let diamond = [h, (m0.0 + px * wd, m0.1 + py * wd), tl, (m0.0 - px * wd, m0.1 - py * wd)];
                cv.polygon(&diamond, col, 0.8);
                cv.stroke_opt(poly(&diamond, true), 1.5, Rgb::grey(0.08), 0.9);
            }
            cv.circle(h.0, h.1, 6.0, Rgb::grey(0.1), 0.9);
            cv.stroke_circle(h.0, h.1, 7.0, 2.0, col, 1.0);
        }

        // channel box
        let (px, py) = (1500.0, 160.0);
        cv.rrect(px, py, 360.0, 60.0 + 34.0 * self.model.bones.len().min(10) as f32, 8.0, Rgb::hex(0x151618), 0.85);
        cv.text("CHANNELS", px + 20.0, py + 20.0, 18.0, Rgb::grey(0.7), 1.0);
        for (i, b) in self.model.bones.iter().take(10).enumerate() {
            let ang = if b.spin != 0.0 { (b.spin * t).to_degrees() % 360.0 } else { b.amp * (TAU * b.freq * t + b.phase).sin() };
            let y = py + 60.0 + i as f32 * 34.0;
            cv.text(b.name, px + 20.0, y, 16.0, side_col(b.side), 0.95);
            cv.text_r(&format!("{ang:+.1}"), px + 340.0, y, 16.0, Rgb::grey(0.85), 0.95);
        }
        cv.label(&format!("RIGGING  {}  V{:03}", self.label, self.version), 60.0, 40.0, 22.0, -1);
        cv.label(&format!("JOINTS {}  CTRLS {}", self.model.bones.len(), ctrls), 60.0, 76.0, 18.0, -1);
        cv.label(&format!("{frame_no:04}"), 1860.0, 1020.0, 22.0, 1);
        gizmo(cv, &view);
    }
}

fn floor_grid(cv: &mut Canvas, model: &Model, view: &View, c: Rgb, a: f32) {
    let ext = model.radius * 1.4;
    let (cx, cz) = (model.center[0], model.center[2]);
    for i in -8..=8 {
        let k = i as f32 / 8.0 * ext;
        let main = i == 0;
        let (x0, y0) = view.screen(v(cx + k, 0.0, cz - ext));
        let (x1, y1) = view.screen(v(cx + k, 0.0, cz + ext));
        cv.line(x0, y0, x1, y1, if main { 2.0 } else { 1.0 }, if main { Rgb::hex(0x5B7BD5) } else { c }, if main { 0.7 } else { a });
        let (x0, y0) = view.screen(v(cx - ext, 0.0, cz + k));
        let (x1, y1) = view.screen(v(cx + ext, 0.0, cz + k));
        cv.line(x0, y0, x1, y1, if main { 2.0 } else { 1.0 }, if main { Rgb::hex(0xD55B5B) } else { c }, if main { 0.7 } else { a });
    }
}

fn gizmo(cv: &mut Canvas, view: &View) {
    let (ox, oy) = (110.0, 960.0);
    for (axis, col, name) in [(v(1.0, 0.0, 0.0), Rgb::hex(0xE5534B), "X"), (v(0.0, 1.0, 0.0), Rgb::hex(0x6CC24A), "Y"), (v(0.0, 0.0, 1.0), Rgb::hex(0x4A8FE5), "Z")] {
        let d = view.rotate(axis);
        let (ex, ey) = (ox + d[0] * 55.0, oy - d[1] * 55.0);
        cv.line(ox, oy, ex, ey, 3.0, col, 1.0);
        cv.text_c(name, ex + d[0] * 18.0, ey - d[1] * 18.0 - 8.0, 16.0, col, 1.0);
    }
}

// ── Models ──────────────────────────────────────────────────────────────────
fn quadruped(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let body = *r.pick(&[Rgb::hex(0xE8DCC2), Rgb::hex(0x9A6B47), Rgb::hex(0xC68E56), Rgb::hex(0xF1ECE2), Rgb::hex(0x8E877F)]);
    let belly = body.lerp(Rgb::WHITE, 0.35);
    let accent = *r.pick(&[Rgb::hex(0xC0392B), Rgb::hex(0x2E86C1), Rgb::hex(0xD4AC0D), Rgb::hex(0x7D3C98)]);
    let dark = Rgb::hex(0x2B2522);
    b.bones[0] = Bone::new("ROOT", v(0.0, 1.0, 0.0), v(0.3, 1.05, 0.0), None).swing(v(0.0, 0.0, 1.0), 3.0, 0.5, 0.0).ctrl(1.2);
    let neck = b.bone(Bone::new("NECK", v(0.42, 1.15, 0.0), v(0.62, 1.72, 0.0), Some(0)).swing(v(0.0, 0.0, 1.0), 12.0, 0.5, 0.6).ctrl(0.5));
    let head = b.bone(Bone::new("HEAD", v(0.62, 1.72, 0.0), v(0.86, 1.76, 0.0), Some(neck)).swing(v(0.0, 0.0, 1.0), 10.0, 1.0, 1.2).ctrl(0.6));
    let tail = b.bone(Bone::new("TAIL", v(-0.52, 1.08, 0.0), v(-0.68, 1.02, 0.0), Some(0)).swing(v(0.0, 1.0, 0.0), 30.0, 1.0, 0.0));
    b.part(ellipsoid(v(0.0, 1.0, 0.0), v(0.56, 0.3, 0.27), 16, 10), body, 0.15, 0);
    b.part(ellipsoid(v(0.0, 1.12, 0.0), v(0.3, 0.2, 0.29), 14, 8), accent, 0.1, 0);
    b.part(tube(v(0.42, 1.1, 0.0), v(0.62, 1.75, 0.0), 0.13, 0.1, 12), body, 0.15, neck);
    b.part(ellipsoid(v(0.68, 1.8, 0.0), v(0.19, 0.13, 0.12), 12, 8), body, 0.15, head);
    b.part(ellipsoid(v(0.84, 1.76, 0.0), v(0.11, 0.08, 0.085), 10, 6), belly, 0.15, head);
    for z in [0.06, -0.06] {
        b.part(tube(v(0.64, 1.9, z), v(0.6, 2.08, z * 1.5), 0.04, 0.0, 6), body, 0.1, head);
        b.part(sphere(v(0.8, 1.84, z * 1.7), 0.025), dark, 0.9, head);
    }
    for (i, (x, z)) in [(0.36, 0.16), (0.36, -0.16), (-0.36, 0.16), (-0.36, -0.16)].into_iter().enumerate() {
        let side = if z > 0.0 { 1 } else { -1 };
        let phase = if i == 0 || i == 3 { 0.0 } else { PI };
        let names = ["LEG_FL", "LEG_FR", "LEG_BL", "LEG_BR"];
        let lb = b.bone(Bone::new(names[i], v(x, 0.88, z), v(x, 0.05, z), Some(0)).swing(v(0.0, 0.0, 1.0), 22.0, 0.5, phase).side(side).ctrl(0.3));
        b.part(tube(v(x, 0.92, z), v(x, 0.02, z), 0.075, 0.055, 10), body, 0.15, lb);
        b.part(cuboid(v(x + 0.02, 0.03, z), v(0.12, 0.06, 0.1)), dark, 0.3, lb);
    }
    b.part(ellipsoid(v(-0.6, 1.06, 0.0), v(0.11, 0.08, 0.08), 8, 6), body, 0.15, tail);
    b.finish()
}

fn bird(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let body = *r.pick(&[Rgb::hex(0x3C4A5C), Rgb::hex(0x5B4B3A), Rgb::hex(0x2F3E46)]);
    let belly = Rgb::hex(0xF4F1EA);
    let accent = Rgb::hex(0xF39C12);
    let dark = Rgb::hex(0x1B1A19);
    b.bones[0] = Bone::new("ROOT", v(0.0, 0.6, 0.0), v(0.0, 0.95, 0.0), None).swing(v(1.0, 0.0, 0.0), 4.0, 1.0, 0.0).ctrl(1.1);
    let head = b.bone(Bone::new("HEAD", v(0.05, 1.0, 0.0), v(0.05, 1.45, 0.0), Some(0)).swing(v(0.0, 1.0, 0.0), 22.0, 0.5, 0.0).ctrl(0.6));
    let wl = b.bone(Bone::new("WING_L", v(0.0, 0.95, 0.36), v(0.0, 0.48, 0.42), Some(0)).swing(v(1.0, 0.0, 0.0), -28.0, 1.0, 0.0).side(1).ctrl(0.35));
    let wr = b.bone(Bone::new("WING_R", v(0.0, 0.95, -0.36), v(0.0, 0.48, -0.42), Some(0)).swing(v(1.0, 0.0, 0.0), 28.0, 1.0, 0.0).side(-1).ctrl(0.35));
    b.part(ellipsoid(v(0.0, 0.62, 0.0), v(0.38, 0.52, 0.36), 16, 10), body, 0.25, 0);
    b.part(ellipsoid(v(0.12, 0.58, 0.0), v(0.3, 0.42, 0.28), 14, 9), belly, 0.2, 0);
    b.part(ellipsoid(v(0.05, 1.22, 0.0), v(0.28, 0.27, 0.27), 14, 9), body, 0.25, head);
    b.part(ellipsoid(v(0.16, 1.2, 0.0), v(0.18, 0.16, 0.2), 12, 8), belly, 0.2, head);
    b.part(tube(v(0.3, 1.2, 0.0), v(0.56, 1.16, 0.0), 0.07, 0.0, 8), accent, 0.4, head);
    for z in [0.11, -0.11] {
        b.part(sphere(v(0.26, 1.3, z), 0.035), dark, 0.9, head);
        b.part(cuboid(v(0.08, 0.03, z * 1.3), v(0.2, 0.05, 0.12)), accent, 0.2, 0);
    }
    b.part(ellipsoid(v(0.0, 0.7, 0.37), v(0.22, 0.32, 0.06), 10, 7), body.scale(0.8), 0.2, wl);
    b.part(ellipsoid(v(0.0, 0.7, -0.37), v(0.22, 0.32, 0.06), 10, 7), body.scale(0.8), 0.2, wr);
    b.finish()
}

fn rock(b: &mut Builder, r: &mut Rng, c: V3, s: f32, bone: usize) {
    let g = ellipsoid(c, v(s * r.range(0.9, 1.3), s * r.range(0.5, 0.8), s * r.range(0.8, 1.1)), 9, 6);
    b.part(jitter(g, s * 0.12, r), Rgb::hex(0x8A857C), 0.1, bone);
}

fn hill(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let ph = r.range(0.0, TAU);
    let h = move |x: f32, z: f32| 0.45 * (-(x * x + z * z) / 0.7).exp() + 0.06 * (3.0 * x + ph).sin() * (2.5 * z).cos();
    b.part(terrain(2.6, 14, h), Rgb::hex(0x9A9A55), 0.05, 0);
    for _ in 0..3 {
        let (x, z) = (r.range(-1.0, 1.0), r.range(-1.0, 1.0));
        let size = r.range(0.12, 0.22);
        rock(&mut b, r, v(x, h(x, z), z), size, 0);
    }
    let (tx, tz) = (0.55, -0.35);
    let ty = h(tx, tz);
    let tree = b.bone(Bone::new("TREE", v(tx, ty, tz), v(tx, ty + 1.1, tz), Some(0)).swing(v(0.0, 0.0, 1.0), 6.0, 0.5, 0.0).ctrl(0.4));
    let top = b.bone(Bone::new("TREE_TOP", v(tx, ty + 0.7, tz), v(tx, ty + 1.3, tz), Some(tree)).swing(v(0.0, 0.0, 1.0), 8.0, 0.5, 0.8));
    b.part(tube(v(tx, ty - 0.05, tz), v(tx, ty + 0.6, tz), 0.06, 0.04, 8), Rgb::hex(0x5B4636), 0.05, tree);
    b.part(tube(v(tx, ty + 0.4, tz), v(tx, ty + 1.05, tz), 0.32, 0.0, 10), Rgb::hex(0x4F6B34), 0.1, tree);
    b.part(tube(v(tx, ty + 0.75, tz), v(tx, ty + 1.35, tz), 0.24, 0.0, 10), Rgb::hex(0x5C7A3D), 0.1, top);
    b.finish()
}

fn mine(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let h = |x: f32, z: f32| 0.04 * (2.0 * x).sin() * (1.7 * z).cos();
    b.part(terrain(2.6, 12, h), Rgb::hex(0x8C7F5E), 0.05, 0);
    let g = ellipsoid(v(-0.2, 0.3, -0.55), v(0.95, 0.65, 0.5), 12, 8);
    b.part(jitter(g, 0.06, r), Rgb::hex(0x7D6E5F), 0.08, 0);
    let wood = Rgb::hex(0x6B4F33);
    b.part(cuboid(v(-0.48, 0.35, 0.0), v(0.1, 0.7, 0.1)), wood, 0.1, 0);
    b.part(cuboid(v(0.08, 0.35, 0.0), v(0.1, 0.7, 0.1)), wood, 0.1, 0);
    b.part(cuboid(v(-0.2, 0.72, 0.0), v(0.76, 0.1, 0.12)), wood, 0.1, 0);
    b.part(cuboid(v(-0.2, 0.33, -0.07), v(0.46, 0.64, 0.04)), Rgb::hex(0x1A1614), 0.0, 0);
    for x in [-0.32, -0.08] {
        b.part(cuboid(v(x, 0.04, 0.62), v(0.04, 0.04, 1.2)), Rgb::hex(0x5A5A5E), 0.7, 0);
    }
    for i in 0..5 {
        b.part(cuboid(v(-0.2, 0.015, 0.15 + i as f32 * 0.24), v(0.42, 0.03, 0.08)), wood, 0.1, 0);
    }
    let lamp = b.bone(Bone::new("LANTERN", v(-0.2, 0.67, 0.08), v(-0.2, 0.5, 0.08), Some(0)).swing(v(0.0, 0.0, 1.0), 20.0, 1.0, 0.0).ctrl(0.25));
    b.part(cuboid(v(-0.2, 0.55, 0.08), v(0.07, 0.1, 0.07)), Rgb::hex(0xF2C14E), 0.6, lamp);
    b.finish()
}

fn pond(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let ph = r.range(0.0, TAU);
    let h = move |x: f32, z: f32| -0.12 * (-(x * x + z * z) / 0.5).exp() + 0.04 * (2.5 * x + ph).sin() * (2.0 * z).cos() + 0.02;
    b.part(terrain(2.6, 14, h), Rgb::hex(0x7E9450), 0.05, 0);
    b.part(ellipsoid(v(0.0, -0.01, 0.0), v(0.85, 0.02, 0.65), 18, 4), Rgb::hex(0x3E7CA8), 1.0, 0);
    for i in 0..6 {
        let a = 0.3 + i as f32 * 0.32;
        let (x, z) = (a.cos() * 0.9, a.sin() * 0.7);
        let names = ["REED_A", "REED_B", "REED_C", "REED_D", "REED_E", "REED_F"];
        let rb = b.bone(Bone::new(names[i], v(x, 0.0, z), v(x, 0.6, z), Some(0)).swing(v(0.0, 0.0, 1.0), 10.0, 0.5, i as f32 * 0.7));
        b.part(tube(v(x, -0.02, z), v(x + 0.03, r.range(0.45, 0.7), z), 0.02, 0.01, 5), Rgb::hex(0x5E7A32), 0.1, rb);
    }
    rock(&mut b, r, v(-0.9, 0.05, -0.4), 0.18, 0);
    rock(&mut b, r, v(0.7, 0.05, -0.65), 0.14, 0);
    b.finish()
}

fn cart(_r: &mut Rng) -> Model {
    let mut b = Builder::new();
    b.bones[0] = Bone::new("ROOT", v(0.0, 0.17, 0.0), v(0.0, 0.6, 0.0), None).ctrl(1.0);
    b.part(cuboid(v(0.0, 0.48, 0.0), v(0.9, 0.4, 0.6)), Rgb::hex(0x6E6259), 0.4, 0);
    b.part(cuboid(v(0.0, 0.69, 0.0), v(0.96, 0.05, 0.66)), Rgb::hex(0x4E453F), 0.5, 0);
    b.part(cuboid(v(0.0, 0.66, 0.0), v(0.8, 0.04, 0.5)), Rgb::hex(0x3A322B), 0.1, 0);
    let names = ["WHEEL_FL", "WHEEL_FR", "WHEEL_BL", "WHEEL_BR"];
    for (i, (x, z)) in [(0.3, 0.33), (0.3, -0.33), (-0.3, 0.33), (-0.3, -0.33)].into_iter().enumerate() {
        let side = if z > 0.0 { 1 } else { -1 };
        let w = b.bone(Bone::new(names[i], v(x, 0.17, z), v(x, 0.17, z + 0.12 * side as f32), Some(0)).spin(v(0.0, 0.0, 1.0), -3.0).side(side).ctrl(0.3));
        b.part(tube(v(x, 0.17, z - 0.04), v(x, 0.17, z + 0.04), 0.17, 0.17, 14), Rgb::hex(0x2E2B29), 0.6, w);
        b.part(cuboid(v(x, 0.17, z + side as f32 * 0.05), v(0.3, 0.04, 0.02)), Rgb::hex(0x8C8C90), 0.8, w);
        b.part(cuboid(v(x, 0.17, z + side as f32 * 0.05), v(0.04, 0.3, 0.02)), Rgb::hex(0x8C8C90), 0.8, w);
    }
    b.finish()
}

fn flower(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let petal = *r.pick(&[Rgb::hex(0xE86A92), Rgb::hex(0x9B6ADB), Rgb::hex(0xF5F2EA), Rgb::hex(0xF29E38)]);
    b.part(tube(v(0.0, 0.0, 0.0), v(0.0, 0.22, 0.0), 0.2, 0.26, 12), Rgb::hex(0xB5651D), 0.2, 0);
    b.part(ellipsoid(v(0.0, 0.22, 0.0), v(0.24, 0.02, 0.24), 12, 4), Rgb::hex(0x4A3424), 0.0, 0);
    let s0 = b.bone(Bone::new("STEM_A", v(0.0, 0.22, 0.0), v(0.0, 0.6, 0.0), Some(0)).swing(v(0.0, 0.0, 1.0), 6.0, 0.5, 0.0).ctrl(0.3));
    let s1 = b.bone(Bone::new("STEM_B", v(0.0, 0.6, 0.0), v(0.04, 0.98, 0.0), Some(s0)).swing(v(0.0, 0.0, 1.0), 8.0, 0.5, 0.5).ctrl(0.25));
    let hd = b.bone(Bone::new("BLOOM", v(0.04, 0.98, 0.0), v(0.04, 1.1, 0.0), Some(s1)).swing(v(1.0, 0.0, 0.0), 12.0, 0.5, 1.0).ctrl(0.45));
    let green = Rgb::hex(0x4F7A32);
    b.part(tube(v(0.0, 0.2, 0.0), v(0.0, 0.6, 0.0), 0.03, 0.028, 6), green, 0.1, s0);
    b.part(tube(v(0.0, 0.6, 0.0), v(0.04, 1.0, 0.0), 0.028, 0.025, 6), green, 0.1, s1);
    b.part(ellipsoid(v(0.12, 0.45, 0.0), v(0.14, 0.02, 0.06), 8, 4), green, 0.2, s0);
    b.part(ellipsoid(v(-0.1, 0.7, 0.02), v(0.12, 0.02, 0.05), 8, 4), green, 0.2, s1);
    for i in 0..6 {
        let a = i as f32 * TAU / 6.0;
        b.part(ellipsoid(v(0.04 + a.cos() * 0.12, 1.02, a.sin() * 0.12), v(0.1, 0.03, 0.1), 8, 5), petal, 0.3, hd);
    }
    b.part(sphere(v(0.04, 1.04, 0.0), 0.06), Rgb::hex(0xF2C94C), 0.3, hd);
    b.finish()
}

fn barrel(_r: &mut Rng) -> Model {
    let mut b = Builder::new();
    b.bones[0] = Bone::new("ROOT", v(0.0, 0.0, 0.0), v(0.0, 0.4, 0.0), None).swing(v(1.0, 0.0, 0.0), 5.0, 1.0, 0.0).ctrl(1.0);
    let wood = Rgb::hex(0x8A5A34);
    let metal = Rgb::hex(0x3F3D3B);
    b.part(tube(v(0.0, 0.0, 0.0), v(0.0, 0.25, 0.0), 0.3, 0.36, 16), wood, 0.2, 0);
    b.part(tube(v(0.0, 0.25, 0.0), v(0.0, 0.5, 0.0), 0.36, 0.36, 16), wood, 0.2, 0);
    b.part(tube(v(0.0, 0.5, 0.0), v(0.0, 0.75, 0.0), 0.36, 0.3, 16), wood, 0.2, 0);
    for (y, rad) in [(0.1, 0.33), (0.38, 0.37), (0.64, 0.33)] {
        b.part(tube(v(0.0, y - 0.02, 0.0), v(0.0, y + 0.02, 0.0), rad, rad, 16), metal, 0.8, 0);
    }
    b.finish()
}

fn bush(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let leaf = Rgb::hex(0x4E7A3A);
    let berry = *r.pick(&[Rgb::hex(0xB0243A), Rgb::hex(0x5B2A86), Rgb::hex(0x2E4FA3)]);
    for i in 0..3 {
        let a = i as f32 * TAU / 3.0;
        let (x, z) = (a.cos() * 0.25, a.sin() * 0.25);
        let names = ["BRANCH_A", "BRANCH_B", "BRANCH_C"];
        let br = b.bone(Bone::new(names[i], v(x * 0.3, 0.1, z * 0.3), v(x, 0.6, z), Some(0)).swing(v(-z, 0.0, x), 9.0, 0.5, i as f32).ctrl(0.3));
        for k in 0..2 {
            let c = v(x * (1.0 + k as f32 * 0.4), 0.35 + k as f32 * 0.22, z * (1.0 + k as f32 * 0.4));
            b.part(jitter(ellipsoid(c, v(0.28, 0.22, 0.28), 10, 7), 0.03, r), leaf.scale(r.range(0.85, 1.1)), 0.1, br);
            for _ in 0..3 {
                let p = add(c, v(r.range(-0.22, 0.22), r.range(-0.1, 0.18), r.range(-0.22, 0.22)));
                b.part(sphere(p, 0.045), berry, 0.8, br);
            }
        }
    }
    b.finish()
}

fn smoke(r: &mut Rng) -> Model {
    let mut b = Builder::new();
    let mut parent = 0;
    let names = ["PUFF_A", "PUFF_B", "PUFF_C", "PUFF_D"];
    let mut bones = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let y = 0.2 + i as f32 * 0.42;
        parent = b.bone(Bone::new(name, v(0.0, y, 0.0), v(0.0, y + 0.42, 0.0), Some(parent)).swing(v(0.0, 0.0, 1.0), 8.0, 0.5, i as f32 * 0.8).ctrl(0.3 + i as f32 * 0.1));
        bones.push(parent);
    }
    for i in 0..7 {
        let fi = i as f32;
        let c = v((fi * 1.3).sin() * 0.12, 0.22 + fi * 0.24, (fi * 0.7).cos() * 0.08);
        let rad = 0.18 + 0.05 * fi;
        let g = ellipsoid(c, v(rad, rad * 0.85, rad), 12, 8);
        b.part(jitter(g, rad * 0.08, r), Rgb::grey(lerp(0.45, 0.82, fi / 6.0)), 0.05, bones[(i / 2).min(3)]);
    }
    b.finish()
}

fn wind(_r: &mut Rng) -> Model {
    let mut b = Builder::new();
    b.bones[0] = Bone::new("ROOT", v(0.0, 0.0, 0.0), v(0.0, 0.5, 0.0), None).spin(v(0.0, 1.0, 0.0), 1.6).ctrl(1.0);
    let mid = b.bone(Bone::new("SWIRL", v(0.0, 0.7, 0.0), v(0.0, 1.4, 0.0), Some(0)).swing(v(0.0, 0.0, 1.0), 10.0, 0.5, 0.0).ctrl(0.6));
    for i in 0..24 {
        let fi = i as f32;
        let a = fi * 0.55;
        let rad = 0.55 * (1.0 - fi / 40.0);
        let c = v(a.cos() * rad, 0.15 + fi * 0.055, a.sin() * rad);
        let col = Rgb::hsv(0.52 + fi * 0.004, 0.25, 0.95);
        b.part(ellipsoid(c, v(0.12, 0.03, 0.06), 8, 4), col, 0.6, if i < 12 { 0 } else { mid });
    }
    b.finish()
}
