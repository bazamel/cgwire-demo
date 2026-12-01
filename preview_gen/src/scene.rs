//! The shot world: a 2.5D parallax landscape with a quadruped hero (and
//! sometimes a bird sidekick), props and one FX element.
//!
//! One `ShotScene` is built per shot from its natural key, and the SAME
//! scene is drawn in a different `Style` for each task of the shot
//! pipeline — so Storyboard → Layout → Animation → … → Compositing of
//! SH00003 all show the same shot at increasing fidelity, the way a real
//! production's versions do. Palette and landscape come from the sequence
//! key, so shots of one sequence share continuity.

use tiny_skia::{Path, Point, Transform};

use crate::font::greek;
use crate::gfx::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    /// Held pencil drawings on a board page (image sequence, no in-betweens).
    Storyboard,
    /// Grey proxies, camera move only, safe-frame overlays.
    Layout,
    /// Rough flat-colour proxies (sequence-level previz).
    Previz,
    /// Viewport playblast: flat colours, full animation, HUD.
    Animation,
    /// Clay materials under the real key/fill lights, cast shadows.
    Lighting,
    /// Dimmed plate + particle sim coloured by attribute, emitter gizmos.
    Fx,
    /// Final beauty render.
    Render,
    /// Render + grade, vignette, flare, grain, 2.39 letterbox.
    Comp,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tod {
    Day,
    Golden,
    Sunset,
    Dusk,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FxKind {
    Dust,
    Snow,
    Smoke,
    Leaves,
    Fireflies,
}

impl FxKind {
    fn name(self) -> &'static str {
        match self {
            FxKind::Dust => "DUST",
            FxKind::Snow => "SNOW",
            FxKind::Smoke => "SMOKE",
            FxKind::Leaves => "LEAVES",
            FxKind::Fireflies => "FIREFLIES",
        }
    }
    fn count(self) -> usize {
        match self {
            FxKind::Dust => 70,
            FxKind::Snow => 260,
            FxKind::Smoke => 44,
            FxKind::Leaves => 36,
            FxKind::Fireflies => 48,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub sky_top: Rgb,
    pub sky_bot: Rgb,
    pub sun: Rgb,
    pub far: Rgb,
    pub mid: Rgb,
    pub near: Rgb,
    pub ground: Rgb,
    pub fog: Rgb,
    pub key: Rgb,
    pub ambient: Rgb,
}

pub fn palette(tod: Tod) -> Palette {
    let h = Rgb::hex;
    match tod {
        Tod::Day => Palette {
            sky_top: h(0x3E7CC9), sky_bot: h(0xBFE0F2), sun: h(0xFFF7DC),
            far: h(0x7F97B8), mid: h(0x6F8C5E), near: h(0x56743F), ground: h(0xB9A65E),
            fog: h(0xC9DDEA), key: Rgb::new(1.0, 0.97, 0.9), ambient: Rgb::new(0.72, 0.8, 0.98),
        },
        Tod::Golden => Palette {
            sky_top: h(0x5D8FCB), sky_bot: h(0xF6DDA8), sun: h(0xFFE3A3),
            far: h(0x8C8FB0), mid: h(0x8E8455), near: h(0x6A6236), ground: h(0xC9A458),
            fog: h(0xEBD9B5), key: Rgb::new(1.1, 0.92, 0.72), ambient: Rgb::new(0.62, 0.68, 0.9),
        },
        Tod::Sunset => Palette {
            sky_top: h(0x2E3A73), sky_bot: h(0xF49A5A), sun: h(0xFFC27A),
            far: h(0x6C5C8E), mid: h(0x7B5468), near: h(0x4A3A4F), ground: h(0x8E6447),
            fog: h(0xD98C6A), key: Rgb::new(1.15, 0.78, 0.55), ambient: Rgb::new(0.5, 0.48, 0.78),
        },
        Tod::Dusk => Palette {
            sky_top: h(0x121C33), sky_bot: h(0x4F6A8F), sun: h(0xE6EDF7),
            far: h(0x33445E), mid: h(0x2A394C), near: h(0x1F2B39), ground: h(0x3C4740),
            fog: h(0x4C6283), key: Rgb::new(0.62, 0.72, 0.95), ambient: Rgb::new(0.32, 0.38, 0.58),
        },
    }
}

pub const INK: Rgb = Rgb::hex(0x22201D);
pub const PAPER: Rgb = Rgb::hex(0xF1ECE1);
const PANEL: Rgb = Rgb::hex(0xFBF9F3);
const EYE: Rgb = Rgb::hex(0x1B1A19);
const ROCK: Rgb = Rgb::hex(0x8A857C);

// ── Scene content ────────────────────────────────────────────────────────────
#[derive(Clone, Copy, PartialEq, Eq)]
enum PropKind {
    Rock,
    Shrub,
    Tuft,
    Fence,
    Tree,
}

#[derive(Clone)]
struct Prop {
    kind: PropKind,
    x: f32,
    y: f32,
    s: f32,
    seed: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Critter {
    Quad,
    Bird,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Walk,
    Hop,
    Idle,
}

#[derive(Clone)]
struct Creature {
    kind: Critter,
    body: Rgb,
    belly: Rgb,
    accent: Rgb,
    scale: f32,
    y: f32,
    x0: f32,
    x1: f32,
    action: Action,
    phase: f32,
}

#[derive(Clone, Copy, Default)]
struct Pose {
    legs: [f32; 4],
    bob: f32,
    neck: f32,
    head: f32,
    tail: f32,
    ear: f32,
    lift: f32,
    squash: f32,
    wing: f32,
}

impl Creature {
    fn x_at(&self, u: f32) -> f32 {
        lerp(self.x0, self.x1, lerp(u, ease(u), 0.35))
    }
    fn facing(&self) -> f32 {
        if self.x1 < self.x0 { -1.0 } else { 1.0 }
    }
    fn pose(&self, u: f32, t: f32, blocking: bool) -> Pose {
        let mut p = Pose { squash: 1.0, ..Pose::default() };
        if blocking {
            return p;
        }
        match (self.kind, self.action) {
            (Critter::Quad, Action::Walk) => {
                let dist = (self.x_at(u) - self.x0).abs();
                let ph = dist / (150.0 * self.scale) * TAU + self.phase;
                let a = 0.42;
                p.legs = [ph.sin() * a, (ph + PI).sin() * a, (ph + PI).sin() * a, ph.sin() * a];
                p.bob = -(2.0 * ph).sin().abs() * 6.0;
                p.neck = (2.0 * ph).sin() * 3.0 - 3.0;
                p.head = (2.0 * ph + 1.0).sin() * 4.0;
                p.tail = (t * 7.0).sin() * 10.0;
                p.ear = (t * 3.0).sin() * 4.0;
            }
            (Critter::Quad, _) => {
                p.bob = (t * 2.6 + self.phase).sin() * 2.5;
                let look = smooth(remap(t, 0.25, 1.0)) - 0.6 * smooth(remap(t, 1.4, 1.95));
                p.neck = -6.0 + 12.0 * look;
                p.head = -12.0 * look + (t * 1.7).sin() * 2.0;
                p.tail = (t * 4.0).sin() * 14.0;
                p.ear = if (0.9..1.25).contains(&t) { ((t - 0.9) * TAU / 0.35).sin() * 18.0 } else { 0.0 };
                p.legs = [0.0, 0.03, -0.02, 0.0];
            }
            (Critter::Bird, Action::Hop) => {
                let s = (u * 2.0 * PI).sin().abs();
                p.lift = s * 70.0;
                p.squash = 1.0 + 0.12 * s - 0.18 * (1.0 - s).powi(6);
                p.wing = s * 35.0;
                p.head = (u * 2.0 * TAU).sin() * 6.0;
            }
            (Critter::Bird, _) => {
                p.wing = (t * 5.0).sin().max(0.0) * 20.0;
                p.head = (t * 2.0 + self.phase).sin() * 10.0;
                p.squash = 1.0 + (t * 3.0).sin() * 0.02;
            }
        }
        p
    }
}

#[derive(Clone)]
struct Ridge {
    pts: Vec<(f32, f32)>,
    color: Rgb,
    depth: f32,
    snow: Option<f32>,
}

fn make_ridge(r: &mut Rng, base: f32, amp: f32, color: Rgb, depth: f32, snow: bool) -> Ridge {
    let ph: Vec<f32> = (0..4).map(|_| r.range(0.0, TAU)).collect();
    let fk = r.range(0.8, 1.25);
    let freqs = [0.0021, 0.0047, 0.011, 0.023];
    let amps = [1.0, 0.5, 0.25, 0.12];
    let total: f32 = amps.iter().sum();
    let pts = (-20..=84)
        .map(|i| {
            let x = i as f32 * 30.0;
            let s: f32 = (0..4).map(|k| amps[k] * (0.5 + 0.5 * (x * freqs[k] * fk + ph[k]).sin())).sum::<f32>() / total;
            (x, base - amp * s.powf(1.3))
        })
        .collect();
    Ridge { pts, color, depth, snow: snow.then_some(base - amp * 0.62) }
}

// ── Look: how a style turns a base colour into paint ────────────────────────
struct Look<'a> {
    style: Style,
    pal: &'a Palette,
    sun_left: bool,
    jitter: u64,
    n: u64,
}

impl<'a> Look<'a> {
    fn colors(&self, base: Rgb, depth: f32) -> (Rgb, Rgb) {
        let p = self.pal;
        match self.style {
            Style::Storyboard => {
                let v = 0.985 - (1.0 - base.luma()) * 0.32;
                let v = (v * 14.0).round() / 14.0;
                (Rgb::grey(v), Rgb::grey(v))
            }
            Style::Layout => {
                let v = 0.8 - 0.42 * depth;
                (Rgb::grey(v), Rgb::grey(v))
            }
            Style::Previz => {
                let c = base.saturate(0.45).lerp(Rgb::grey(0.62), 0.2);
                (c, c)
            }
            Style::Animation => {
                let c = base.saturate(0.7);
                (c.scale(1.06), c.scale(0.74))
            }
            Style::Lighting => {
                let clay = Rgb::grey(0.8);
                let fog = (1.0 - depth).powf(1.6) * 0.6;
                (clay.mul(p.key).lerp(p.fog, fog), clay.mul(p.ambient).scale(0.5).lerp(p.fog, fog))
            }
            Style::Fx => {
                let c = base.saturate(0.15).scale(0.32).lerp(Rgb::hex(0x1A2130), 0.35);
                (c, c)
            }
            Style::Render | Style::Comp => {
                let fog = (1.0 - depth).powf(1.5) * 0.7;
                (
                    base.mul(p.key).scale(1.08).lerp(p.fog, fog),
                    base.mul(p.ambient).scale(0.62).lerp(p.fog, fog * 0.9),
                )
            }
        }
    }

    fn shape(&mut self, cv: &mut Canvas, path: Option<Path>, base: Rgb, depth: f32) {
        let Some(path) = path else { return };
        let (lit, shade) = self.colors(base, depth);
        match self.style {
            Style::Storyboard => {
                cv.fill(&path, lit, 1.0);
                self.sketch(cv, &path);
            }
            Style::Layout => {
                cv.fill(&path, lit, 1.0);
                cv.stroke(&path, 1.6, Rgb::grey(0.12), 0.55);
            }
            Style::Previz | Style::Fx => cv.fill(&path, lit, 1.0),
            _ => {
                let b = path.bounds();
                let (x0, x1) = if self.sun_left { (b.left(), b.right()) } else { (b.right(), b.left()) };
                cv.fill_linear(&path, (x0, b.top()), lit, (x1, b.bottom()), shade, 1.0);
            }
        }
    }

    fn line(&mut self, cv: &mut Canvas, pts: &[(f32, f32)], w: f32, base: Rgb, depth: f32) {
        let Some(p) = poly(pts, false) else { return };
        if self.style == Style::Storyboard {
            cv.stroke(&p, 2.0, INK, 0.8);
        } else {
            let (lit, _) = self.colors(base, depth);
            cv.stroke(&p, w, lit, 1.0);
        }
    }

    /// Two jittered pencil passes over a shape's outline.
    fn sketch(&mut self, cv: &mut Canvas, path: &Path) {
        let b = path.bounds();
        let (cx, cy) = (b.left() + b.width() / 2.0, b.top() + b.height() / 2.0);
        for k in 0..2 {
            let h = hash2(self.jitter, self.n);
            self.n += 1;
            let jx = (hashf(h, 1) - 0.5) * 5.0;
            let jy = (hashf(h, 2) - 0.5) * 5.0;
            let rot = (hashf(h, 3) - 0.5) * 0.9;
            let s = 1.0 + (hashf(h, 4) - 0.5) * 0.012;
            let t = Transform::from_translate(-cx, -cy)
                .post_scale(s, s)
                .post_rotate(rot)
                .post_translate(cx + jx, cy + jy);
            if let Some(p2) = path.clone().transform(t) {
                let (w, a) = if k == 0 { (2.6, 0.85) } else { (1.3, 0.45) };
                cv.stroke(&p2, w, INK, a);
            }
        }
    }
}

// ── The shot ─────────────────────────────────────────────────────────────────
pub struct ShotScene {
    pub seq_label: String,
    pub label: String,
    pub tod: Tod,
    pub fx: FxKind,
    pub grade: Grade,
    pub focal: u32,
    pub duration: f32,
    seed: u64,
    pal: Palette,
    horizon: f32,
    gph: f32,
    ridges: Vec<Ridge>,
    props: Vec<Prop>,
    hero: Creature,
    buddy: Option<Creature>,
    zoom0: f32,
    zoom1: f32,
    follow: f32,
    sun: (f32, f32),
    clouds: Vec<(f32, f32, f32)>,
    campfire: Option<(f32, f32)>,
    version: u32,
}

impl ShotScene {
    pub fn new(global_seed: u64, episode: &str, sequence: &str, shot: &str, duration: f32) -> Self {
        let seq_seed = hash_str(hash_str(global_seed, episode), sequence);
        let seed = hash_str(seq_seed, shot);
        let mut sr = Rng::new(seq_seed);
        let mut r = Rng::new(seed);

        // Sequence-level continuity: time of day, landscape, grade.
        let tod = *sr.pick(&[Tod::Day, Tod::Golden, Tod::Sunset, Tod::Dusk]);
        let pal = palette(tod);
        let horizon = sr.range(560.0, 640.0);
        let gph = sr.range(0.0, TAU);
        let ridges = vec![
            make_ridge(&mut sr, horizon - 30.0, 300.0, pal.far, 0.12, true),
            make_ridge(&mut sr, horizon + 20.0, 170.0, pal.mid, 0.35, false),
            make_ridge(&mut sr, horizon + 75.0, 80.0, pal.near, 0.6, false),
        ];
        let grade = match tod {
            Tod::Day => Grade { lift: Rgb::new(0.0, 0.01, 0.03), gamma: Rgb::new(1.0, 1.0, 1.0), gain: Rgb::new(1.03, 1.01, 0.97), contrast: 1.1, sat: 1.12 },
            Tod::Golden => Grade { lift: Rgb::new(0.02, 0.01, 0.04), gamma: Rgb::new(1.03, 1.0, 0.96), gain: Rgb::new(1.07, 1.0, 0.88), contrast: 1.08, sat: 1.1 },
            Tod::Sunset => Grade { lift: Rgb::new(0.0, 0.03, 0.06), gamma: Rgb::new(1.02, 0.98, 0.98), gain: Rgb::new(1.08, 0.97, 0.86), contrast: 1.14, sat: 1.15 },
            Tod::Dusk => Grade { lift: Rgb::new(0.0, 0.02, 0.05), gamma: Rgb::new(0.97, 1.0, 1.06), gain: Rgb::new(0.92, 0.99, 1.1), contrast: 1.12, sat: 0.95 },
        };

        // Shot-level: hero action, framing, props, FX.
        let walking = r.chance(0.6);
        let dir = if r.chance(0.5) { 1.0 } else { -1.0 };
        let (x0, x1) = if walking {
            let x0 = 960.0 - dir * r.range(150.0, 380.0);
            (x0, x0 + dir * r.range(260.0, 460.0))
        } else {
            let x = r.range(720.0, 1200.0);
            (x, x + dir * 0.01)
        };
        let body = *r.pick(&[Rgb::hex(0xE8DCC2), Rgb::hex(0x9A6B47), Rgb::hex(0xC68E56), Rgb::hex(0xF1ECE2), Rgb::hex(0x8E877F)]);
        let hero = Creature {
            kind: Critter::Quad,
            body,
            belly: body.lerp(Rgb::WHITE, 0.35),
            accent: *r.pick(&[Rgb::hex(0xC0392B), Rgb::hex(0x2E86C1), Rgb::hex(0xD4AC0D), Rgb::hex(0x7D3C98)]),
            scale: r.range(0.9, 1.15),
            y: r.range(870.0, 930.0),
            x0,
            x1,
            action: if walking { Action::Walk } else { Action::Idle },
            phase: r.range(0.0, TAU),
        };
        let buddy = r.chance(0.45).then(|| {
            let bx = (hero.x0 + hero.x1) / 2.0 + if r.chance(0.5) { 1.0 } else { -1.0 } * r.range(260.0, 420.0);
            let hop = r.chance(0.6);
            let bdir = if r.chance(0.5) { 1.0 } else { -1.0 };
            Creature {
                kind: Critter::Bird,
                body: Rgb::hex(0x3C4A5C),
                belly: Rgb::hex(0xF4F1EA),
                accent: Rgb::hex(0xF39C12),
                scale: r.range(0.75, 0.9),
                y: hero.y + r.range(-50.0, 40.0),
                x0: bx,
                x1: bx + bdir * if hop { 140.0 } else { 0.01 },
                action: if hop { Action::Hop } else { Action::Idle },
                phase: r.range(0.0, TAU),
            }
        });

        let (zoom, follow, focal) = *r.pick(&[(1.0, 0.35, 28), (1.3, 0.65, 50), (1.65, 0.85, 85)]);
        let (zoom0, zoom1) = match r.below(3) {
            0 => (zoom, zoom),
            1 => (zoom, zoom * 1.14),
            _ => (zoom * 1.14, zoom),
        };

        let fx = match tod {
            Tod::Dusk => *r.pick(&[FxKind::Fireflies, FxKind::Snow, FxKind::Smoke]),
            Tod::Day => *r.pick(&[FxKind::Dust, FxKind::Leaves, FxKind::Snow, FxKind::Smoke]),
            _ => *r.pick(&[FxKind::Dust, FxKind::Leaves, FxKind::Smoke]),
        };
        let hero_mid = (hero.x0 + hero.x1) / 2.0;
        let campfire = (fx == FxKind::Smoke).then(|| {
            let side = if hero.facing() > 0.0 { -1.0 } else { 1.0 };
            (hero_mid + side * r.range(330.0, 480.0), hero.y - r.range(25.0, 50.0))
        });

        let mut props = Vec::new();
        for _ in 0..(4 + r.below(4)) {
            let kind = *r.pick(&[PropKind::Rock, PropKind::Rock, PropKind::Shrub, PropKind::Tuft, PropKind::Tuft, PropKind::Fence, PropKind::Tree]);
            let y = r.range(horizon + 110.0, 1060.0);
            let mut x = r.range(-200.0, 2120.0);
            if y > hero.y - 10.0 && (x - hero_mid).abs() < 320.0 {
                x += if x < hero_mid { -460.0 } else { 460.0 };
            }
            let s = (0.35 + 1.1 * remap(y, horizon + 90.0, VH)) * if kind == PropKind::Tree { 0.85 } else { 1.0 };
            props.push(Prop { kind, x, y, s, seed: r.next() });
        }
        props.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));

        let sun = match tod {
            Tod::Day => (r.range(300.0, 1620.0), r.range(150.0, 230.0)),
            Tod::Golden => (r.range(260.0, 1660.0), horizon - r.range(230.0, 300.0)),
            Tod::Sunset => (r.range(300.0, 1620.0), horizon - r.range(70.0, 120.0)),
            Tod::Dusk => (r.range(300.0, 1620.0), r.range(130.0, 200.0)),
        };
        let clouds = (0..(2 + r.below(4))).map(|_| (r.range(-100.0, 2020.0), r.range(90.0, horizon - 280.0), r.range(50.0, 120.0))).collect();

        ShotScene {
            seq_label: sequence.to_string(),
            label: shot.to_string(),
            tod,
            fx,
            grade,
            focal,
            duration,
            seed,
            pal,
            horizon,
            gph,
            ridges,
            props,
            hero,
            buddy,
            zoom0,
            zoom1,
            follow,
            sun,
            clouds,
            campfire,
            version: 1 + (seed % 5) as u32,
        }
    }

    /// Sky, far ridge, ground colours — for cheap thumbnails in edit UIs.
    pub fn thumb_colors(&self) -> (Rgb, Rgb, Rgb) {
        (self.pal.sky_bot.lerp(self.pal.sky_top, 0.4), self.pal.far, self.pal.ground)
    }

    pub fn hero_x(&self, u: f32) -> f32 {
        self.hero.x_at(u)
    }

    pub fn zoom(&self, u: f32) -> f32 {
        lerp(self.zoom0, self.zoom1, ease(u))
    }

    /// Camera for a layer at `depth` (0 = sky, 1 = foreground): parallax
    /// pan following the hero plus a push/pull zoom about the hero's torso.
    fn cam(&self, u: f32, depth: f32) -> Transform {
        let z = self.zoom(u);
        let cx = lerp(960.0, self.hero.x_at(u), self.follow);
        let fy = self.hero.y - 150.0 * self.hero.scale;
        let k = 0.2 + 0.8 * depth;
        let zd = 1.0 + (z - 1.0) * k;
        let px = (cx - 960.0) * k;
        Transform::from_row(zd, 0.0, 0.0, zd, 960.0 - (960.0 + px) * zd, fy - fy * zd)
    }

    fn ground_y(&self, x: f32) -> f32 {
        self.horizon + 85.0 + 14.0 * (x * 0.0021 + self.gph).sin()
    }

    // ── entry points ───────────────────────────────────────────────────────
    /// One frame of this shot's preview for the given task style.
    pub fn render(&self, cv: &mut Canvas, style: Style, frame: u32, nframes: u32, fps: f32) {
        let u = frame as f32 / (nframes.max(2) - 1) as f32;
        let t = frame as f32 / fps;
        match style {
            Style::Storyboard => self.draw_storyboard(cv, frame, nframes),
            _ => self.draw_at(cv, style, u, t, 1001 + frame, true, 0),
        }
    }

    /// Draw the shot into the current 1920x1080 frame of `cv` (which may be
    /// transformed/clipped into a sub-rect by the caller).
    pub fn draw_at(&self, cv: &mut Canvas, style: Style, u: f32, t: f32, frame_no: u32, hud: bool, jitter: u64) {
        let mut look = Look { style, pal: &self.pal, sun_left: self.sun.0 < 960.0, jitter, n: 0 };
        self.draw_sky(cv, style);

        cv.save();
        cv.concat(self.cam(u, 0.02));
        self.draw_sun(cv, &mut look);
        cv.restore();

        cv.save();
        cv.concat(self.cam(u, 0.06));
        self.draw_clouds(cv, &mut look, t);
        cv.restore();

        for rd in &self.ridges {
            cv.save();
            cv.concat(self.cam(u, rd.depth));
            self.draw_ridge(cv, &mut look, rd);
            cv.restore();
        }

        cv.save();
        cv.concat(self.cam(u, 0.75));
        self.draw_ground(cv, &mut look);
        cv.restore();

        let particles = matches!(style, Style::Storyboard | Style::Fx | Style::Render | Style::Comp);
        cv.save();
        cv.concat(self.cam(u, 0.92));
        self.draw_actors(cv, &mut look, u, t);
        if particles {
            self.world_particles(cv, style, t);
        }
        cv.restore();
        if particles {
            self.screen_particles(cv, style, t);
        }

        if style == Style::Comp {
            self.comp_post(cv, u, frame_no);
        }
        if hud {
            self.draw_hud(cv, style, frame_no);
        }
    }

    // ── storyboard page ────────────────────────────────────────────────────
    fn draw_storyboard(&self, cv: &mut Canvas, frame: u32, nframes: u32) {
        const PX: f32 = 240.0;
        const PY: f32 = 46.0;
        const K: f32 = 0.75;
        let panels = 4u32;
        let p = (frame * panels / nframes.max(1)).min(panels - 1);
        let u = p as f32 / (panels - 1) as f32;
        let t = u * self.duration;

        cv.clear(PAPER);
        for i in 0..6 {
            let y = 920.0 + i as f32 * 28.0;
            cv.line(PX, y, PX + VW * K, y, 1.0, Rgb::hex(0xB8C7D9), 0.35);
        }

        cv.save();
        cv.translate(PX, PY);
        cv.scale(K, K);
        cv.clip_rect(0.0, 0.0, VW, VH);
        self.draw_at(cv, Style::Storyboard, u, t, 0, false, hash2(self.seed, p as u64));
        self.storyboard_arrows(cv, u);
        cv.restore();
        cv.stroke_rect(PX, PY, VW * K, VH * K, 4.0, INK, 0.9);

        let ty = PY + VH * K + 24.0;
        cv.text(&format!("{} / {}", self.seq_label, self.label), PX, ty, 24.0, INK, 0.9);
        cv.text_r(&format!("PANEL {} OF {}", p + 1, panels), PX + VW * K, ty, 24.0, INK, 0.9);
        cv.text("ACTION", PX, ty + 46.0, 17.0, INK, 0.75);
        greek(cv, PX + 120.0, ty + 54.0, 980.0, hash2(self.seed, 70 + p as u64), INK, 0.35);
        cv.text("DIALOG", PX, ty + 82.0, 17.0, INK, 0.75);
        greek(cv, PX + 120.0, ty + 90.0, 560.0, hash2(self.seed, 90 + p as u64), INK, 0.35);
    }

    fn storyboard_arrows(&self, cv: &mut Canvas, u: f32) {
        let red = Rgb::hex(0xC0392B);
        if (self.zoom1 - self.zoom0).abs() > 0.02 {
            let inward = self.zoom1 > self.zoom0;
            for (cx, cy, dx, dy) in [(110.0, 110.0, 1.0, 1.0), (1810.0, 110.0, -1.0, 1.0), (110.0, 970.0, 1.0, -1.0), (1810.0, 970.0, -1.0, -1.0)] {
                let (a, b) = ((cx, cy), (cx + dx * 130.0, cy + dy * 75.0));
                let (a, b) = if inward { (a, b) } else { (b, a) };
                cv.arrow(a, b, 7.0, red, 0.85);
            }
            cv.text(if inward { "PUSH IN" } else { "PULL OUT" }, 150.0, 200.0, 28.0, red, 0.85);
        }
        if self.hero.action == Action::Walk {
            let mut pt = [Point::from_xy(self.hero.x_at(u), self.hero.y - 30.0)];
            self.cam(u, 0.92).map_points(&mut pt);
            let f = self.hero.facing();
            let a = (pt[0].x + f * 60.0, pt[0].y + 40.0);
            cv.arrow(a, (a.0 + f * 240.0, a.1), 8.0, red, 0.85);
            if self.follow > 0.5 {
                cv.arrow((960.0 - f * 220.0, 70.0), (960.0 + f * 220.0, 70.0), 6.0, red, 0.8);
                cv.text_c("PAN", 960.0, 92.0, 26.0, red, 0.8);
            }
        }
    }

    // ── layers ─────────────────────────────────────────────────────────────
    fn draw_sky(&self, cv: &mut Canvas, style: Style) {
        let p = &self.pal;
        let h = self.horizon;
        let mut sky = |a: Rgb, b: Rgb, g1: f32| cv.vgrad_strips(0.0, 0.0, VW, VH, 0.0, g1, &[(0.0, a), (1.0, b)]);
        match style {
            Style::Storyboard => cv.rect(0.0, 0.0, VW, VH, PANEL, 1.0),
            Style::Layout => sky(Rgb::grey(0.86), Rgb::grey(0.74), VH),
            Style::Previz => sky(
                p.sky_top.saturate(0.35).lerp(Rgb::grey(0.55), 0.3),
                p.sky_bot.saturate(0.35).lerp(Rgb::grey(0.7), 0.3),
                h,
            ),
            Style::Animation => sky(Rgb::hex(0x5E6E82), Rgb::hex(0xA9B4C0), h),
            Style::Fx => sky(Rgb::hex(0x0D1118), Rgb::hex(0x222937), VH),
            Style::Lighting => sky(p.sky_top.saturate(0.8), p.sky_bot.saturate(0.8), h),
            Style::Render | Style::Comp => cv.vgrad_strips(
                0.0, 0.0, VW, VH, 0.0, h + 60.0,
                &[(0.0, p.sky_top), (0.75, p.sky_bot), (1.0, p.sky_bot.lerp(Rgb::WHITE, 0.25))],
            ),
        }
    }

    fn draw_sun(&self, cv: &mut Canvas, look: &mut Look) {
        let (sx, sy) = self.sun;
        let dusk = self.tod == Tod::Dusk;
        match look.style {
            Style::Storyboard => {
                look.shape(cv, circle_path(sx, sy, 40.0), Rgb::WHITE, 0.02);
                for i in 0..8 {
                    let a = i as f32 * TAU / 8.0;
                    cv.line(sx + a.cos() * 58.0, sy + a.sin() * 58.0, sx + a.cos() * 80.0, sy + a.sin() * 80.0, 2.0, INK, 0.6);
                }
            }
            Style::Layout | Style::Fx => {}
            Style::Previz | Style::Animation => cv.circle(sx, sy, 38.0, self.pal.sun.saturate(0.4), 0.9),
            _ => {
                cv.glow(sx, sy, if dusk { 260.0 } else { 520.0 }, self.pal.sun, if dusk { 0.2 } else { 0.45 });
                cv.glow(sx, sy, 160.0, self.pal.sun, if dusk { 0.3 } else { 0.6 });
                cv.circle(sx, sy, if dusk { 30.0 } else { 42.0 }, self.pal.sun.lerp(Rgb::WHITE, 0.4), 1.0);
                if dusk {
                    cv.circle(sx - 8.0, sy - 6.0, 7.0, self.pal.sun.scale(0.85), 0.8);
                    cv.circle(sx + 10.0, sy + 8.0, 5.0, self.pal.sun.scale(0.85), 0.8);
                }
            }
        }
    }

    fn draw_clouds(&self, cv: &mut Canvas, look: &mut Look, t: f32) {
        if matches!(look.style, Style::Layout | Style::Fx) {
            return;
        }
        let blobs = [(-1.0, 0.1, 0.55), (-0.4, -0.25, 0.75), (0.3, -0.15, 0.7), (0.95, 0.12, 0.5), (0.1, 0.15, 0.6)];
        let p = &self.pal;
        for &(cx, cy, s) in &self.clouds {
            let cx = cx + t * 8.0 * (1.0 + s / 100.0);
            for (k, &(bx, by, br)) in blobs.iter().enumerate() {
                let (x, y, rx, ry) = (cx + bx * s, cy + by * s, br * s * 1.2, br * s * 0.8);
                match look.style {
                    Style::Storyboard => {
                        if k % 2 == 0 {
                            look.shape(cv, ellipse_path(x, y, rx, ry, 0.0), Rgb::WHITE, 0.05);
                        }
                    }
                    Style::Previz | Style::Animation => cv.ellipse(x, y, rx, ry, 0.0, Rgb::grey(0.88), 0.75),
                    _ => {
                        cv.ellipse(x, y + 10.0, rx, ry, 0.0, p.sky_bot.lerp(p.sky_top, 0.45), 0.55);
                        cv.ellipse(x, y, rx, ry * 0.92, 0.0, p.sky_bot.lerp(Rgb::WHITE, 0.55).mul(p.key), 0.85);
                    }
                }
            }
        }
    }

    fn draw_ridge(&self, cv: &mut Canvas, look: &mut Look, rd: &Ridge) {
        // Close the ridge just below the ground line rather than at the frame
        // bottom: the ground covers the rest, and skipping that overdraw is
        // most of the per-frame fill cost.
        let bottom = self.horizon + 160.0;
        let mut pts = rd.pts.clone();
        pts.push((2520.0, bottom));
        pts.push((-600.0, bottom));
        look.shape(cv, poly(&pts, true), rd.color, rd.depth);
        if let (Some(thr), true) = (rd.snow, matches!(look.style, Style::Render | Style::Comp | Style::Lighting | Style::Previz | Style::Animation)) {
            let edge = |x: f32| thr + 16.0 * (x * 0.045).sin();
            let mut cap: Vec<(f32, f32)> = rd.pts.iter().map(|&(x, y)| (x, y.min(edge(x)))).collect();
            cap.extend(rd.pts.iter().rev().map(|&(x, _)| (x, edge(x))));
            look.shape(cv, poly(&cap, true), Rgb::hex(0xF4F6FA), rd.depth);
        }
    }

    fn draw_ground(&self, cv: &mut Canvas, look: &mut Look) {
        let mut pts: Vec<(f32, f32)> = (-24..=84).map(|i| {
            let x = i as f32 * 30.0;
            (x, self.ground_y(x))
        }).collect();
        pts.push((2520.0, 1500.0));
        pts.push((-720.0, 1500.0));
        look.shape(cv, poly(&pts, true), self.pal.ground, 0.75);
        if matches!(look.style, Style::Render | Style::Comp | Style::Lighting | Style::Animation) {
            for (k, off) in [(0, 60.0), (1, 170.0), (2, 320.0)] {
                let kf = k as f32;
                let top: Vec<(f32, f32)> = (-12..=42).map(|i| {
                    let x = i as f32 * 60.0;
                    (x, self.ground_y(x) + off + 10.0 * (x * 0.004 + kf).sin())
                }).collect();
                let mut band = top.clone();
                band.extend(top.iter().rev().map(|&(x, y)| (x, y + 40.0 + 20.0 * kf)));
                look.shape(cv, poly(&band, true), self.pal.ground.scale(0.9 - kf * 0.03), 0.8 + kf * 0.06);
            }
        }
    }

    fn draw_actors(&self, cv: &mut Canvas, look: &mut Look, u: f32, t: f32) {
        let hy = self.hero.y;
        for pr in self.props.iter().filter(|p| p.y < hy) {
            self.draw_prop(cv, look, pr, t);
        }
        self.draw_shadow(cv, look.style, &self.hero, u);
        if let Some(b) = &self.buddy {
            self.draw_shadow(cv, look.style, b, u);
        }
        if let Some((fx, fy)) = self.campfire {
            self.draw_campfire(cv, look, fx, fy, t);
        }
        let mut cs: Vec<&Creature> = vec![&self.hero];
        if let Some(b) = &self.buddy {
            cs.push(b);
        }
        cs.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
        for c in cs {
            self.draw_creature(cv, look, c, u, t);
        }
        for pr in self.props.iter().filter(|p| p.y >= hy) {
            self.draw_prop(cv, look, pr, t);
        }
    }

    fn draw_shadow(&self, cv: &mut Canvas, style: Style, c: &Creature, u: f32) {
        let a = match style {
            Style::Lighting => 0.5,
            Style::Render | Style::Comp => 0.38,
            Style::Animation => 0.14,
            Style::Previz => 0.18,
            _ => return,
        };
        let x = if style == Style::Previz { lerp(c.x0, c.x1, u) } else { c.x_at(u) };
        let dir = if self.sun.0 < 960.0 { 1.0 } else { -1.0 };
        let w = if c.kind == Critter::Quad { 115.0 } else { 60.0 } * c.scale;
        cv.ellipse(x + dir * w * 0.35, c.y + 2.0, w, 15.0 * c.scale, 0.0, self.pal.ambient.scale(0.15), a);
    }

    fn draw_prop(&self, cv: &mut Canvas, look: &mut Look, pr: &Prop, t: f32) {
        let d = 0.6 + 0.4 * remap(pr.y, self.horizon, VH);
        let (x, y, s) = (pr.x, pr.y, pr.s);
        let mut r = Rng::new(pr.seed);
        match pr.kind {
            PropKind::Rock => {
                let n = 9;
                let pts: Vec<(f32, f32)> = (0..n).map(|i| {
                    let a = PI + (i as f32 / (n - 1) as f32) * PI;
                    let rad = 46.0 * s * r.range(0.75, 1.1);
                    (x + a.cos() * rad * 1.3, y + a.sin() * rad * 0.8)
                }).collect();
                look.shape(cv, poly(&pts, true), ROCK, d);
            }
            PropKind::Shrub => {
                for (ox, oy, rr) in [(-30.0, -25.0, 30.0), (30.0, -24.0, 28.0), (0.0, -40.0, 36.0), (10.0, -15.0, 30.0)] {
                    look.shape(cv, circle_path(x + ox * s, y + oy * s, rr * s), Rgb::hex(0x6E7F3C), d);
                }
            }
            PropKind::Tuft => {
                let sway = (t * 2.2 + pr.seed as f32 * 0.001).sin() * 6.0 * s;
                for i in 0..9 {
                    let dx = (i as f32 - 4.0) * 5.0 * s;
                    let hgt = r.range(35.0, 70.0) * s;
                    look.line(cv, &[(x + dx, y), (x + dx * 1.8 + sway, y - hgt)], 3.0 * s, Rgb::hex(0xD0B66A), d);
                }
            }
            PropKind::Fence => {
                let posts: Vec<f32> = (0..3).map(|i| x + i as f32 * 120.0 * s).collect();
                for &px in &posts {
                    look.shape(cv, rect_path(px - 6.0 * s, y - 90.0 * s, 12.0 * s, 90.0 * s), Rgb::hex(0x6B5644), d);
                }
                for wy in [60.0, 30.0] {
                    let pts: Vec<(f32, f32)> = posts.windows(2).flat_map(|w| {
                        [(w[0], y - wy * s), ((w[0] + w[1]) / 2.0, y - wy * s + 6.0 * s), (w[1], y - wy * s)]
                    }).collect();
                    look.line(cv, &pts, 2.0, Rgb::hex(0x9A9A9A), d);
                }
            }
            PropKind::Tree => {
                let sway = (t * 1.5 + (pr.seed % 100) as f32).sin() * 3.0 * s;
                look.shape(cv, poly(&[(x - 8.0 * s, y), (x + 8.0 * s, y), (x + 5.0 * s + sway * 0.3, y - 110.0 * s), (x - 5.0 * s + sway * 0.3, y - 110.0 * s)], true), Rgb::hex(0x5B4636), d);
                for (ox, oy, rx, ry) in [(-35.0, -110.0, 45.0, 38.0), (35.0, -112.0, 45.0, 38.0), (0.0, -140.0, 60.0, 50.0)] {
                    look.shape(cv, ellipse_path(x + ox * s + sway, y + oy * s, rx * s, ry * s, 0.0), Rgb::hex(0x4F6B34), d);
                }
            }
        }
    }

    fn draw_campfire(&self, cv: &mut Canvas, look: &mut Look, fx: f32, fy: f32, t: f32) {
        for i in 0..7 {
            let a = PI + i as f32 / 6.0 * PI;
            look.shape(cv, ellipse_path(fx + a.cos() * 48.0, fy + 4.0 + a.sin() * 10.0, 15.0, 9.0, 0.0), ROCK, 0.9);
        }
        look.shape(cv, ellipse_path(fx, fy - 6.0, 44.0, 9.0, 18.0), Rgb::hex(0x5B4030), 0.9);
        look.shape(cv, ellipse_path(fx, fy - 6.0, 44.0, 9.0, -18.0), Rgb::hex(0x6B4A36), 0.9);
        let emissive = matches!(look.style, Style::Render | Style::Comp | Style::Lighting | Style::Animation | Style::Fx | Style::Previz);
        if matches!(look.style, Style::Render | Style::Comp | Style::Lighting) {
            cv.glow(fx, fy - 30.0, 170.0, Rgb::hex(0xFF8A3D), 0.35);
        }
        for (k, col) in [Rgb::hex(0xE8551E), Rgb::hex(0xF59A23), Rgb::hex(0xFFE08A)].iter().enumerate() {
            let kf = k as f32;
            let h = (62.0 - kf * 16.0) * (1.0 + 0.15 * (t * 14.0 + kf).sin());
            let w = 26.0 - kf * 6.0;
            let tip = (t * 9.0 + kf).sin() * 8.0;
            let pts = [(fx - w, fy - 8.0), (fx - w * 0.6, fy - 8.0 - h * 0.5), (fx + tip, fy - 8.0 - h), (fx + w * 0.6, fy - 8.0 - h * 0.5), (fx + w, fy - 8.0)];
            if emissive && look.style != Style::Previz {
                cv.polygon(&pts, *col, 0.95);
            } else {
                look.shape(cv, poly(&pts, true), *col, 0.9);
            }
        }
    }

    // ── creatures ──────────────────────────────────────────────────────────
    fn draw_creature(&self, cv: &mut Canvas, look: &mut Look, c: &Creature, u: f32, t: f32) {
        let blocking = matches!(look.style, Style::Layout | Style::Previz);
        let p = c.pose(u, t, blocking);
        let x = if blocking { lerp(c.x0, c.x1, u) } else { c.x_at(u) };
        let f = c.facing();
        cv.save();
        cv.translate(x, c.y - p.lift);
        cv.scale(f * c.scale / p.squash.sqrt(), c.scale * p.squash);
        let sun_left = look.sun_left;
        if f < 0.0 {
            look.sun_left = !sun_left;
        }
        match (c.kind, blocking) {
            (Critter::Quad, false) => quad(cv, look, c, &p),
            (Critter::Quad, true) => quad_proxy(cv, look, c),
            (Critter::Bird, false) => bird(cv, look, c, &p),
            (Critter::Bird, true) => bird_proxy(cv, look, c),
        }
        look.sun_left = sun_left;
        cv.restore();
    }

    // ── particles ──────────────────────────────────────────────────────────
    fn world_particles(&self, cv: &mut Canvas, style: Style, t: f32) {
        let dur = self.duration.max(0.1);
        match self.fx {
            FxKind::Dust => {
                let n = FxKind::Dust.count();
                let walking = self.hero.action == Action::Walk;
                let sc = self.hero.scale;
                for i in 0..n {
                    let h = hash2(self.seed ^ 0xD057, i as u64);
                    let b = (i as f32 / n as f32) * (dur + 0.4) - 0.4;
                    let life = 0.9 + 0.5 * hashf(h, 1);
                    let age = t - b;
                    if age < 0.0 || age > life {
                        continue;
                    }
                    let ub = (b / dur).clamp(0.0, 1.0);
                    let spread = if walking { 120.0 * sc } else { 900.0 };
                    let ex = self.hero.x_at(ub) + (hashf(h, 2) - 0.5) * spread;
                    let ey = self.hero.y - 5.0 + (hashf(h, 3) - 0.5) * 20.0;
                    let vx = (hashf(h, 4) - 0.5) * 70.0 - self.hero.facing() * 30.0;
                    let vy = -(15.0 + 45.0 * hashf(h, 5));
                    let (x, y) = (ex + vx * age, ey + vy * age + 10.0 * age * age);
                    let fr = age / life;
                    let r = (12.0 + 50.0 * fr) * sc;
                    let a = 0.32 * (1.0 - fr) * remap(age, 0.0, 0.12);
                    let col = Rgb::hex(0xC8B08A).mul(self.pal.key).lerp(self.pal.fog, 0.2);
                    puff(cv, style, x, y, r, col, a, fr, (vx, vy));
                }
                if style == Style::Fx {
                    let y = self.hero.y;
                    cv.line(self.hero.x0, y + 6.0, self.hero.x1.max(self.hero.x0 + 1.0), y + 6.0, 2.0, Rgb::hex(0x4FD1FF), 0.8);
                    for x in [self.hero.x0, self.hero.x1] {
                        cv.stroke_circle(x, y + 6.0, 8.0, 2.0, Rgb::hex(0x4FD1FF), 0.8);
                    }
                }
            }
            FxKind::Smoke => {
                let Some((cx, cy)) = self.campfire else { return };
                let n = FxKind::Smoke.count();
                for i in 0..n {
                    let h = hash2(self.seed ^ 0x5A0E, i as u64);
                    let b = (i as f32 / n as f32) * (dur + 1.2) - 1.2;
                    let life = 1.8 + 0.5 * hashf(h, 1);
                    let age = t - b;
                    if age < 0.0 || age > life {
                        continue;
                    }
                    let fr = age / life;
                    let vx = 40.0 + 30.0 * hashf(h, 2);
                    let vy = -(90.0 + 40.0 * hashf(h, 3));
                    let x = cx + vx * age + (age * 2.0 + i as f32).sin() * 15.0 * age;
                    let y = cy - 50.0 + vy * age;
                    let r = 14.0 + 55.0 * fr;
                    let a = 0.42 * (1.0 - fr) * remap(age, 0.0, 0.15);
                    let col = Rgb::grey(lerp(0.42, 0.78, fr)).mul(self.pal.key.lerp(Rgb::WHITE, 0.5));
                    puff(cv, style, x, y, r, col, a, fr, (vx, vy));
                }
                if style == Style::Fx {
                    cv.stroke_circle(cx, cy - 20.0, 40.0, 2.0, Rgb::hex(0x4FD1FF), 0.85);
                    cv.line(cx, cy - 20.0, cx, cy - 120.0, 2.0, Rgb::hex(0x4FD1FF), 0.85);
                }
            }
            _ => {}
        }
    }

    fn screen_particles(&self, cv: &mut Canvas, style: Style, t: f32) {
        let fxs = style == Style::Fx;
        match self.fx {
            FxKind::Snow => {
                for i in 0..FxKind::Snow.count() {
                    let h = hash2(self.seed ^ 0x5E0, i as u64);
                    let depth = hashf(h, 1);
                    let speed = lerp(40.0, 140.0, depth);
                    let y = (hashf(h, 2) * 1200.0 + speed * t).rem_euclid(1200.0) - 60.0;
                    let x = hashf(h, 3) * 2100.0 - 90.0 + (t * 1.5 + i as f32).sin() * 12.0 + t * 25.0;
                    let r = lerp(1.6, 5.0, depth);
                    match style {
                        Style::Storyboard => {
                            if i % 4 == 0 {
                                cv.circle(x, y, r, INK, 0.5);
                            }
                        }
                        Style::Fx => {
                            let c = Rgb::hsv(0.55 - 0.45 * depth, 0.7, 1.0);
                            cv.line(x, y - speed * 0.06, x, y, 1.4, c, 0.5);
                            cv.circle(x, y, r * 0.8, c, 0.95);
                        }
                        _ => cv.circle(x, y, r, Rgb::WHITE.mul(self.pal.key.lerp(Rgb::WHITE, 0.6)), 0.55 + 0.35 * depth),
                    }
                }
                if fxs {
                    cv.polyline(&[(200.0, 30.0), (1720.0, 30.0), (1860.0, 110.0), (60.0, 110.0), (200.0, 30.0)], 2.0, Rgb::hex(0x4FD1FF), 0.7);
                }
            }
            FxKind::Leaves => {
                let cols = [Rgb::hex(0xC0782F), Rgb::hex(0x8A9A3A), Rgb::hex(0xD4A23A)];
                for i in 0..FxKind::Leaves.count() {
                    let h = hash2(self.seed ^ 0x1EAF, i as u64);
                    let k = lerp(0.6, 1.4, hashf(h, 1));
                    let x = (hashf(h, 2) * 2300.0 + 420.0 * t * k).rem_euclid(2300.0) - 200.0;
                    let y = hashf(h, 3) * 900.0 + 80.0 + (t * 2.0 + i as f32).sin() * 40.0 + 30.0 * t;
                    let rot = t * 220.0 * (hashf(h, 4) - 0.5) * 2.0 + hashf(h, 5) * 360.0;
                    let s = lerp(0.7, 1.6, hashf(h, 6));
                    match style {
                        Style::Storyboard => {
                            if i % 3 == 0 {
                                cv.stroke_opt(ellipse_path(x, y, 10.0 * s, 4.0 * s, rot), 1.6, INK, 0.6);
                            }
                        }
                        Style::Fx => {
                            let c = Rgb::hsv(0.12 + 0.4 * hashf(h, 1), 0.75, 1.0);
                            cv.line(x - 420.0 * k * 0.05, y, x, y, 1.4, c, 0.5);
                            cv.circle(x, y, 3.5 * s, c, 0.95);
                        }
                        _ => cv.ellipse(x, y, 10.0 * s, 4.5 * s, rot, cols[i % 3].mul(self.pal.key), 0.95),
                    }
                }
                if fxs {
                    cv.arrow((80.0, 60.0), (300.0, 60.0), 4.0, Rgb::hex(0x4FD1FF), 0.85);
                    cv.label("WIND", 80.0, 80.0, 18.0, -1);
                }
            }
            FxKind::Fireflies => {
                for i in 0..FxKind::Fireflies.count() {
                    let h = hash2(self.seed ^ 0xF1F1, i as u64);
                    let bx = hashf(h, 1) * 1920.0;
                    let by = self.horizon + 40.0 + hashf(h, 2) * 380.0;
                    let x = bx + (t * lerp(0.6, 1.6, hashf(h, 3)) + i as f32).sin() * 30.0;
                    let y = by + (t * lerp(0.8, 1.8, hashf(h, 4)) + i as f32 * 0.7).cos() * 20.0;
                    let a = 0.5 + 0.5 * (t * 6.0 + i as f32).sin();
                    match style {
                        Style::Storyboard => {
                            if i % 4 == 0 {
                                cv.stroke_circle(x, y, 5.0, 1.4, INK, 0.5);
                            }
                        }
                        Style::Fx => {
                            let c = Rgb::hsv(0.2 + 0.4 * a, 0.8, 1.0);
                            cv.circle(x, y, 3.0, c, 0.95);
                            cv.stroke_circle(x, y, 10.0, 1.0, c, 0.35);
                        }
                        _ => {
                            cv.glow(x, y, 16.0, Rgb::hex(0xD9FF7A), 0.5 * a);
                            cv.circle(x, y, 2.5, Rgb::hex(0xF4FFD0), 0.6 + 0.4 * a);
                        }
                    }
                }
                if fxs {
                    cv.stroke_rect(40.0, self.horizon + 20.0, 1840.0, 420.0, 2.0, Rgb::hex(0x4FD1FF), 0.6);
                }
            }
            _ => {}
        }
    }

    // ── compositing post ───────────────────────────────────────────────────
    fn comp_post(&self, cv: &mut Canvas, u: f32, frame_no: u32) {
        if self.tod != Tod::Dusk {
            let mut sp = [Point::from_xy(self.sun.0, self.sun.1)];
            self.cam(u, 0.02).map_points(&mut sp);
            let (sx, sy) = (sp[0].x, sp[0].y);
            if sy < self.horizon {
                let (dx, dy) = (960.0 - sx, 540.0 - sy);
                for (k, r, a) in [(0.35, 50.0, 0.10), (0.7, 90.0, 0.06), (1.15, 30.0, 0.12), (1.6, 140.0, 0.05)] {
                    cv.glow(sx + dx * k, sy + dy * k, r, self.pal.sun, a);
                }
            }
        }
        let lut = self.grade.lut();
        let rect = cv.device_rect(0.0, 0.0, VW, VH);
        // film grain: a 128x128 noise tile, shifted every frame
        let seed = hash2(self.seed, frame_no as u64);
        let tile: Vec<f32> = (0..128 * 128).map(|i| (hashf(self.seed ^ 0x6A1, i as u64) - 0.5) * 0.045).collect();
        let (ox, oy) = ((seed & 127) as usize, ((seed >> 8) & 127) as usize);
        cv.map_pixels(rect, |x, y, nx, ny, c| {
            lut.apply(c);
            let (dx, dy) = (nx - 0.5, ny - 0.5);
            let v = 1.0 - 0.7 * (dx * dx + dy * dy);
            let g = tile[((y + oy) & 127) * 128 + ((x + ox) & 127)];
            for ch in c.iter_mut() {
                *ch = *ch * v + g;
            }
        });
        let bar = (VH - VW / 2.39) / 2.0;
        cv.rect(0.0, 0.0, VW, bar, Rgb::BLACK, 1.0);
        cv.rect(0.0, VH - bar, VW, bar, Rgb::BLACK, 1.0);
    }

    // ── HUD per department ─────────────────────────────────────────────────
    fn draw_hud(&self, cv: &mut Canvas, style: Style, frame_no: u32) {
        let id = format!("{} / {}", self.seq_label, self.label);
        let frame = format!("{frame_no:04}");
        let focal = format!("{}MM", self.focal);
        match style {
            Style::Layout => {
                let c = Rgb::WHITE;
                for (inset, a) in [(0.05, 0.45), (0.1, 0.25)] {
                    cv.stroke_rect(VW * inset, VH * inset, VW * (1.0 - 2.0 * inset), VH * (1.0 - 2.0 * inset), 2.0, c, a);
                }
                for i in 1..3 {
                    let (x, y) = (VW * i as f32 / 3.0, VH * i as f32 / 3.0);
                    cv.line(x, 0.0, x, VH, 1.5, c, 0.18);
                    cv.line(0.0, y, VW, y, 1.5, c, 0.18);
                }
                cv.line(940.0, 540.0, 980.0, 540.0, 2.0, c, 0.6);
                cv.line(960.0, 520.0, 960.0, 560.0, 2.0, c, 0.6);
                cv.label(&format!("LAYOUT  {id}"), 60.0, 40.0, 22.0, -1);
                cv.label(&format!("CAM_MAIN  {focal}"), 1860.0, 40.0, 22.0, 1);
                cv.label(&format!("V{:03}", self.version), 60.0, 1020.0, 22.0, -1);
                cv.label(&frame, 1860.0, 1020.0, 22.0, 1);
            }
            Style::Previz => {
                cv.label(&format!("PREVIZ  {id}"), 60.0, 40.0, 22.0, -1);
                cv.label(&focal, 1860.0, 40.0, 22.0, 1);
                cv.label(&frame, 1860.0, 1020.0, 22.0, 1);
            }
            Style::Animation => {
                cv.label(&format!("{id}  ANIM V{:03}", self.version), 60.0, 1020.0, 22.0, -1);
                cv.label(&frame, 1860.0, 1020.0, 22.0, 1);
                cv.label(&format!("PERSP  {focal}"), 60.0, 40.0, 22.0, -1);
                cv.label("24 FPS", 1860.0, 40.0, 22.0, 1);
            }
            Style::Lighting => {
                let k = match self.tod {
                    Tod::Day => 5600,
                    Tod::Golden => 4300,
                    Tod::Sunset => 3200,
                    Tod::Dusk => 7500,
                };
                cv.label(&format!("LIGHTING  {id}"), 60.0, 40.0, 22.0, -1);
                cv.label(&format!("KEY {k}K  FILL 7000K  EXP +0.3"), 60.0, 1020.0, 22.0, -1);
                cv.label(&frame, 1860.0, 1020.0, 22.0, 1);
            }
            Style::Fx => {
                cv.label(&format!("FX  {id}"), 60.0, 40.0, 22.0, -1);
                cv.label(&format!("SIM {}  PTS {}", self.fx.name(), self.fx.count()), 60.0, 1020.0, 22.0, -1);
                cv.label(&format!("CACHE {frame}"), 1860.0, 1020.0, 22.0, 1);
            }
            _ => {}
        }
    }
}

/// One particle, drawn per department: soft puff in the beauty, attribute-
/// coloured point + velocity line in the FX view, a pencil ring on a board.
fn puff(cv: &mut Canvas, style: Style, x: f32, y: f32, r: f32, col: Rgb, a: f32, age: f32, v: (f32, f32)) {
    match style {
        Style::Fx => {
            let c = Rgb::hsv(0.13 + 0.5 * age, 0.75, 1.0);
            cv.line(x, y, x + v.0 * 0.12, y + v.1 * 0.12, 1.4, c, 0.6);
            cv.circle(x, y, 3.5, c, 0.95);
            cv.stroke_circle(x, y, r * 0.6, 1.0, c, 0.25);
        }
        Style::Storyboard => {
            if (x as i32 + y as i32) % 3 == 0 {
                cv.stroke_circle(x, y, r * 0.6, 1.5, INK, 0.45 * a.min(1.0) / 0.32);
            }
        }
        _ => {
            if let Some(p) = circle_path(x, y, r) {
                cv.fill_radial(&p, (x, y), r, &[(0.0, col, a), (0.6, col, a * 0.6), (1.0, col, 0.0)]);
            }
        }
    }
}

// ── creature drawings (local space, facing +x, origin at the feet) ──────────
fn leg(cv: &mut Canvas, look: &mut Look, hip: (f32, f32), ang: f32, color: Rgb, d: f32) {
    let len = 128.0;
    let (s, c) = ang.sin_cos();
    let foot = (hip.0 + len * s, hip.1 + len * c);
    let (nx, ny) = (c, -s);
    let (w0, w1) = (13.0, 9.0);
    look.shape(
        cv,
        poly(&[(hip.0 + nx * w0, hip.1 + ny * w0), (foot.0 + nx * w1, foot.1 + ny * w1), (foot.0 - nx * w1, foot.1 - ny * w1), (hip.0 - nx * w0, hip.1 - ny * w0)], true),
        color,
        d,
    );
    look.shape(cv, ellipse_path(foot.0 + 3.0, foot.1 - 3.0, 12.0, 6.0, 0.0), color.scale(0.45), d);
}

fn quad(cv: &mut Canvas, look: &mut Look, c: &Creature, p: &Pose) {
    let d = 0.92;
    let far = c.body.scale(0.82);
    leg(cv, look, (55.0, -125.0 + p.bob), p.legs[1], far, d);
    leg(cv, look, (-62.0, -125.0 + p.bob), p.legs[3], far, d);
    look.shape(cv, ellipse_path(-102.0, -160.0 + p.bob, 18.0, 13.0, -20.0 + p.tail), c.body, d);
    look.shape(cv, ellipse_path(0.0, -150.0 + p.bob, 102.0, 54.0, 0.0), c.body, d);
    if !matches!(look.style, Style::Storyboard) {
        look.shape(cv, ellipse_path(5.0, -122.0 + p.bob, 70.0, 22.0, 0.0), c.belly, d);
    }
    look.shape(cv, rrect_path(-48.0, -200.0 + p.bob, 96.0, 62.0, 14.0), c.accent, d);
    look.line(cv, &[(-44.0, -170.0 + p.bob), (44.0, -170.0 + p.bob)], 5.0, c.accent.lerp(Rgb::WHITE, 0.5), d);
    look.line(cv, &[(-44.0, -155.0 + p.bob), (44.0, -155.0 + p.bob)], 5.0, c.accent.scale(0.6), d);
    leg(cv, look, (65.0, -125.0 + p.bob), p.legs[0], c.body, d);
    leg(cv, look, (-55.0, -125.0 + p.bob), p.legs[2], c.body, d);

    cv.save();
    cv.translate(72.0, -168.0 + p.bob);
    cv.rotate(p.neck);
    look.shape(cv, poly(&[(-22.0, 10.0), (20.0, 14.0), (44.0, -150.0), (12.0, -156.0)], true), c.body, d);
    cv.translate(28.0, -150.0);
    cv.rotate(p.head);
    cv.save();
    cv.rotate(p.ear);
    look.shape(cv, poly(&[(-14.0, -14.0), (-20.0, -56.0), (-4.0, -20.0)], true), c.body.scale(0.85), d);
    cv.restore();
    look.shape(cv, ellipse_path(6.0, -4.0, 34.0, 25.0, -8.0), c.body, d);
    look.shape(cv, poly(&[(0.0, -18.0), (-2.0, -60.0), (12.0, -20.0)], true), c.body, d);
    look.shape(cv, ellipse_path(36.0, 6.0, 22.0, 16.0, 5.0), c.belly, d);
    cv.circle(16.0, -8.0, 4.5, EYE, 1.0);
    cv.restore();
}

fn quad_proxy(cv: &mut Canvas, look: &mut Look, c: &Creature) {
    let d = 0.92;
    for hx in [-62.0, 62.0] {
        look.shape(cv, rect_path(hx - 10.0, -115.0, 20.0, 115.0), c.body, d);
    }
    look.shape(cv, rrect_path(-105.0, -205.0, 210.0, 105.0, 10.0), c.body, d);
    look.shape(cv, poly(&[(55.0, -180.0), (92.0, -180.0), (122.0, -320.0), (90.0, -326.0)], true), c.body, d);
    look.shape(cv, rrect_path(86.0, -350.0, 82.0, 46.0, 6.0), c.body, d);
}

fn bird(cv: &mut Canvas, look: &mut Look, c: &Creature, p: &Pose) {
    let d = 0.92;
    look.shape(cv, ellipse_path(-14.0, -3.0, 16.0, 6.0, 0.0), c.accent, d);
    look.shape(cv, ellipse_path(16.0, -3.0, 16.0, 6.0, 0.0), c.accent, d);
    look.shape(cv, ellipse_path(0.0, -78.0, 56.0, 74.0, 0.0), c.body, d);
    look.shape(cv, ellipse_path(14.0, -70.0, 38.0, 56.0, 0.0), c.belly, d);
    cv.save();
    cv.translate(-12.0, -120.0);
    cv.rotate(-p.wing);
    look.shape(cv, ellipse_path(0.0, 35.0, 18.0, 46.0, 10.0), c.body.scale(0.8), d);
    cv.restore();
    cv.save();
    cv.translate(8.0, -150.0);
    cv.rotate(p.head);
    look.shape(cv, ellipse_path(2.0, -18.0, 40.0, 38.0, 0.0), c.body, d);
    look.shape(cv, ellipse_path(16.0, -12.0, 20.0, 18.0, 0.0), c.belly, d);
    look.shape(cv, poly(&[(34.0, -22.0), (66.0, -14.0), (34.0, -6.0)], true), c.accent, d);
    cv.circle(20.0, -26.0, 5.0, EYE, 1.0);
    cv.restore();
}

fn bird_proxy(cv: &mut Canvas, look: &mut Look, c: &Creature) {
    let d = 0.92;
    look.shape(cv, rrect_path(-55.0, -150.0, 110.0, 150.0, 18.0), c.body, d);
    look.shape(cv, rrect_path(-30.0, -215.0, 75.0, 65.0, 8.0), c.body, d);
}
