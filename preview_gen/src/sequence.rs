//! Sequence previews: Previz → Editing → Color Grading. They are built from
//! the sequence's own shot scenes, so the edit shows the same shots the
//! shot-level previews do.

use crate::gfx::*;
use crate::scene::{ShotScene, Style};

pub struct SeqCtx {
    pub ep_label: String,
    pub label: String,
    project: String,
    shots: Vec<ShotScene>,
    lengths: Vec<u32>,
    seed: u64,
}

impl SeqCtx {
    pub fn new(global_seed: u64, ep: &str, seq: &str, shot_names: &[String], project: &str, duration: f32) -> Self {
        let seed = hash_str(hash_str(global_seed ^ 0x5E9, ep), seq);
        let names: Vec<String> = if shot_names.is_empty() { vec!["SH00000".to_string()] } else { shot_names.to_vec() };
        let shots: Vec<ShotScene> = names.iter().take(8).map(|s| ShotScene::new(global_seed, ep, seq, s, duration)).collect();
        let lengths = (0..shots.len()).map(|i| 36 + (hash2(seed, i as u64) % 60) as u32).collect();
        SeqCtx { ep_label: ep.to_string(), label: seq.to_string(), project: project.to_uppercase(), shots, lengths, seed }
    }

    fn sub_view(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
        cv.translate(x, y);
        cv.scale(w / VW, h / VH);
        cv.clip_rect(0.0, 0.0, VW, VH);
    }

    // ── Previz: rough proxies, cutting between shots, top-down camera map ──
    pub fn draw_previz(&self, cv: &mut Canvas, frame: u32, nframes: u32, fps: f32) {
        let k = self.shots.len().min(3) as u32;
        let seg = (frame * k / nframes.max(1)).min(k - 1);
        let (f0, f1) = (seg * nframes / k, (seg + 1) * nframes / k);
        let u = (frame - f0) as f32 / (f1 - f0).saturating_sub(1).max(1) as f32;
        let shot = &self.shots[seg as usize];
        shot.draw_at(cv, Style::Previz, u, frame as f32 / fps, 1001 + frame, true, 0);

        let (mx, my, mw, mh) = (1540.0, 720.0, 340.0, 300.0);
        cv.rrect(mx, my, mw, mh, 8.0, Rgb::hex(0x15171B), 0.85);
        cv.text("TOP", mx + 14.0, my + 14.0, 14.0, Rgb::grey(0.7), 1.0);
        for i in 1..6 {
            let gy = my + i as f32 * mh / 6.0;
            cv.line(mx + 10.0, gy, mx + mw - 10.0, gy, 1.0, Rgb::grey(0.4), 0.4);
        }
        let hx = mx + 20.0 + (shot.hero_x(u) / VW) * (mw - 40.0);
        let hy = my + 110.0;
        let cam = (mx + mw / 2.0, my + mh - 40.0);
        let spread = 160.0 / shot.zoom(u);
        cv.polygon(&[cam, (hx - spread * 0.5, hy - 30.0), (hx + spread * 0.5, hy - 30.0)], Rgb::hex(0x4FD1FF), 0.18);
        cv.polyline(&[(hx - spread * 0.5, hy - 30.0), cam, (hx + spread * 0.5, hy - 30.0)], 2.0, Rgb::hex(0x4FD1FF), 0.9);
        cv.rect(cam.0 - 14.0, cam.1, 28.0, 20.0, Rgb::hex(0x4FD1FF), 0.9);
        cv.circle(hx, hy, 9.0, Rgb::hex(0xF5D33F), 1.0);
        cv.text(&format!("SH {}/{}", seg + 1, k), mx + mw - 90.0, my + 14.0, 14.0, Rgb::grey(0.7), 1.0);
    }

    // ── Editing: NLE with bin, viewer, inspector and a moving playhead ──────
    pub fn draw_editing(&self, cv: &mut Canvas, frame: u32, nframes: u32, fps: f32) {
        let u = frame as f32 / (nframes.max(2) - 1) as f32;
        let total: u32 = self.lengths.iter().sum();
        let pos = u * total as f32;
        let mut acc = 0.0;
        let mut cur = 0;
        for (i, l) in self.lengths.iter().enumerate() {
            if pos < acc + *l as f32 || i + 1 == self.lengths.len() {
                cur = i;
                break;
            }
            acc += *l as f32;
        }
        let local = ((pos - acc) / self.lengths[cur] as f32).clamp(0.0, 1.0);

        cv.clear(Rgb::hex(0x232427));
        cv.rect(0.0, 0.0, VW, 40.0, Rgb::hex(0x1A1B1E), 1.0);
        cv.text(&format!("EDIT  -  {} / {} / {}  CUT V00{}", self.project, self.ep_label, self.label, 1 + self.seed % 4), 20.0, 13.0, 15.0, Rgb::grey(0.75), 1.0);

        // bin
        cv.rect(10.0, 50.0, 440.0, 560.0, Rgb::hex(0x2B2C30), 1.0);
        cv.text("BIN", 26.0, 64.0, 14.0, Rgb::grey(0.6), 1.0);
        for i in 0..8 {
            let s = &self.shots[i % self.shots.len()];
            let (x, y) = (26.0 + (i % 2) as f32 * 210.0, 96.0 + (i / 2) as f32 * 126.0);
            thumb(cv, s, x, y, 190.0, 88.0);
            cv.text(&s.label, x, y + 96.0, 12.0, Rgb::grey(0.75), 1.0);
        }

        // viewer
        let (vx, vy, vw, vh) = (480.0, 60.0, 960.0, 540.0);
        cv.save();
        Self::sub_view(cv, vx, vy, vw, vh);
        let shot = &self.shots[cur];
        shot.draw_at(cv, Style::Render, local, local * shot.duration, 1001 + frame, false, 0);
        cv.restore();
        cv.stroke_rect(vx, vy, vw, vh, 2.0, Rgb::grey(0.1), 1.0);

        // inspector
        cv.rect(1460.0, 50.0, 450.0, 560.0, Rgb::hex(0x2B2C30), 1.0);
        cv.text("INSPECTOR", 1480.0, 64.0, 14.0, Rgb::grey(0.6), 1.0);
        let len = self.lengths[cur];
        let start: u32 = self.lengths[..cur].iter().sum();
        let tc = |f: u32| format!("01:00:{:02}:{:02}", f / 24, f % 24);
        let rows = [
            ("CLIP", shot.label.clone()),
            ("IN", tc(start)),
            ("OUT", tc(start + len)),
            ("DURATION", format!("{len} FR")),
            ("SPEED", "1.0X".to_string()),
            ("SOURCE", format!("{}_COMP", shot.label)),
        ];
        for (i, (k, v)) in rows.iter().enumerate() {
            let y = 110.0 + i as f32 * 44.0;
            cv.text(k, 1480.0, y, 16.0, Rgb::grey(0.55), 1.0);
            cv.text(v, 1640.0, y, 16.0, Rgb::grey(0.85), 1.0);
        }

        // timeline
        let (t0, t1) = (180.0, 1890.0);
        let tx = |f: f32| t0 + (t1 - t0) * f / total as f32;
        cv.rect(0.0, 625.0, VW, 455.0, Rgb::hex(0x1C1D20), 1.0);
        cv.rect(t0, 640.0, t1 - t0, 28.0, Rgb::hex(0x2A2B2F), 1.0);
        let mut f = 0;
        while f <= total {
            cv.line(tx(f as f32), 652.0, tx(f as f32), 668.0, 1.2, Rgb::grey(0.5), 1.0);
            if f % 48 == 0 {
                cv.text(&tc(f), tx(f as f32) + 4.0, 644.0, 10.0, Rgb::grey(0.65), 1.0);
            }
            f += 12;
        }
        let tracks = [("V2", 690.0, 60.0), ("V1", 760.0, 90.0), ("A1", 865.0, 75.0), ("A2", 950.0, 75.0)];
        for (name, y, h) in tracks {
            cv.rect(10.0, y, 160.0, h, Rgb::hex(0x2B2C30), 1.0);
            cv.text(name, 26.0, y + h / 2.0 - 8.0, 16.0, Rgb::grey(0.8), 1.0);
            cv.rect(t0, y, t1 - t0, h, Rgb::hex(0x26272A), 1.0);
        }
        let mut acc = 0.0;
        for (i, (s, l)) in self.shots.iter().zip(&self.lengths).enumerate() {
            let (x0, x1) = (tx(acc), tx(acc + *l as f32));
            let w = x1 - x0 - 2.0;
            cv.rrect(x0, 760.0, w, 90.0, 4.0, Rgb::hex(0x3D6FB6), 1.0);
            thumb(cv, s, x0 + 4.0, 764.0, (w - 8.0).min(110.0).max(4.0), 60.0);
            cv.text(&s.label, x0 + 6.0, 830.0, 11.0, Rgb::WHITE, 0.9);
            if i == cur {
                cv.stroke_rrect(x0, 760.0, w, 90.0, 4.0, 3.0, Rgb::WHITE, 0.9);
            }
            // dialogue on A1
            let mut wave = Vec::new();
            let mut bot = Vec::new();
            let mut x = x0 + 4.0;
            while x < x1 - 6.0 {
                let e = (hashf(hash2(self.seed, i as u64), (x * 0.25) as u64) * 0.8 + 0.2) * 26.0 * ((x - x0) * 0.05).sin().abs();
                wave.push((x, 902.0 - e));
                bot.push((x, 902.0 + e));
                x += 4.0;
            }
            cv.rrect(x0, 865.0, w, 75.0, 4.0, Rgb::hex(0x2E7D5B), 1.0);
            wave.extend(bot.into_iter().rev());
            cv.polygon(&wave, Rgb::hex(0x8FE3B9), 0.85);
            acc += *l as f32;
        }
        // title overlay on V2 and music bed on A2
        cv.rrect(tx(total as f32 * 0.05), 690.0, tx(total as f32 * 0.3) - tx(total as f32 * 0.05), 60.0, 4.0, Rgb::hex(0x7D52B5), 1.0);
        cv.text("TITLE", tx(total as f32 * 0.05) + 8.0, 712.0, 12.0, Rgb::WHITE, 0.9);
        cv.rrect(t0, 950.0, t1 - t0, 75.0, 4.0, Rgb::hex(0x2E6E7D), 1.0);
        let mut x = t0 + 4.0;
        let mut top = Vec::new();
        let mut bot = Vec::new();
        while x < t1 - 4.0 {
            let e = 10.0 + 18.0 * (0.5 + 0.5 * (x * 0.09).sin()) * (0.6 + 0.4 * hashf(self.seed, (x * 0.5) as u64));
            top.push((x, 987.0 - e));
            bot.push((x, 987.0 + e));
            x += 4.0;
        }
        top.extend(bot.into_iter().rev());
        cv.polygon(&top, Rgb::hex(0x8FD3E3), 0.8);

        let px = tx(pos);
        cv.line(px, 640.0, px, 1040.0, 2.0, Rgb::hex(0xFF4D4D), 1.0);
        cv.polygon(&[(px - 9.0, 640.0), (px + 9.0, 640.0), (px, 656.0)], Rgb::hex(0xFF4D4D), 1.0);
        let _ = fps;
    }

    // ── Color Grading: before/after wipe, wheels, node graph, RGB parade ───
    pub fn draw_grading(&self, cv: &mut Canvas, frame: u32, nframes: u32, fps: f32) {
        let u = frame as f32 / (nframes.max(2) - 1) as f32;
        let shot = &self.shots[(self.seed % self.shots.len() as u64) as usize];
        cv.clear(Rgb::hex(0x1B1C1F));
        let (vx, vy, vw, vh) = (320.0, 24.0, 1280.0, 720.0);
        cv.save();
        Self::sub_view(cv, vx, vy, vw, vh);
        let su = 0.3 + 0.4 * u;
        shot.draw_at(cv, Style::Render, su, su * shot.duration, 1001 + frame, false, 0);
        cv.restore();

        let wipe = 0.3 + 0.4 * ease(1.0 - (2.0 * u - 1.0).abs());
        let rect = cv.device_rect(vx, vy, vw, vh);
        let lut = shot.grade.lut();
        cv.map_pixels(rect, |_x, _y, nx, _ny, c| {
            if nx < wipe {
                // flat "log" camera look
                let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                for ch in c.iter_mut() {
                    *ch = 0.18 + (l + (*ch - l) * 0.55) * 0.62;
                }
            } else {
                lut.apply(c);
            }
        });
        let wx = vx + vw * wipe;
        cv.line(wx, vy, wx, vy + vh, 3.0, Rgb::WHITE, 0.9);
        cv.label("SOURCE", wx - 20.0, vy + 20.0, 16.0, 1);
        cv.label("GRADED", wx + 20.0, vy + 20.0, 16.0, -1);
        cv.label(&format!("{} / {}", self.label, shot.label), vx + 16.0, vy + vh - 36.0, 16.0, -1);

        // node graph
        cv.rect(0.0, 765.0, VW, 315.0, Rgb::hex(0x232428), 1.0);
        cv.text("NODES", 30.0, 785.0, 14.0, Rgb::grey(0.6), 1.0);
        let nodes = [(60.0, 850.0, "01 PRIMARY"), (220.0, 940.0, "02 SKIN"), (380.0, 850.0, "03 VIGNETTE")];
        for w in nodes.windows(2) {
            cv.line(w[0].0 + 130.0, w[0].1 + 30.0, w[1].0, w[1].1 + 30.0, 2.0, Rgb::grey(0.6), 0.8);
        }
        for (x, y, name) in nodes {
            cv.rrect(x, y, 130.0, 60.0, 8.0, Rgb::hex(0x3A3C41), 1.0);
            cv.circle(x + 14.0, y + 14.0, 5.0, Rgb::hex(0x58D68D), 1.0);
            cv.text(name, x + 12.0, y + 32.0, 12.0, Rgb::grey(0.85), 1.0);
        }

        // colour wheels
        let g = shot.grade;
        let wheels = [("LIFT", g.lift.scale(6.0)), ("GAMMA", Rgb::new(g.gamma.r - 1.0, g.gamma.g - 1.0, g.gamma.b - 1.0).scale(6.0)), ("GAIN", Rgb::new(g.gain.r - 1.0, g.gain.g - 1.0, g.gain.b - 1.0).scale(4.0))];
        for (i, (name, off)) in wheels.iter().enumerate() {
            let (cx, cy, r) = (700.0 + i as f32 * 240.0, 915.0, 95.0);
            for k in 0..36 {
                let a0 = (k as f32 * 10.0 - 90.0).to_radians();
                let a1 = ((k + 1) as f32 * 10.0 - 90.0).to_radians();
                cv.polygon(
                    &[(cx + a0.cos() * r, cy + a0.sin() * r), (cx + a1.cos() * r, cy + a1.sin() * r), (cx + a1.cos() * (r - 12.0), cy + a1.sin() * (r - 12.0)), (cx + a0.cos() * (r - 12.0), cy + a0.sin() * (r - 12.0))],
                    Rgb::hsv(k as f32 / 36.0, 0.8, 0.9),
                    1.0,
                );
            }
            cv.circle(cx, cy, r - 14.0, Rgb::hex(0x2C2D31), 1.0);
            cv.line(cx - 20.0, cy, cx + 20.0, cy, 1.0, Rgb::grey(0.5), 0.6);
            cv.line(cx, cy - 20.0, cx, cy + 20.0, 1.0, Rgb::grey(0.5), 0.6);
            // puck: chroma offset of the grade, nudged as the colourist works
            let (ox, oy) = ((off.r - off.b) * 70.0, (off.b - off.g) * 70.0 - (off.r - off.g) * 30.0);
            let wob = smooth(u) * 8.0;
            let (px, py) = (cx + ox.clamp(-60.0, 60.0) + wob * (t_sin(u, i)), cy + oy.clamp(-60.0, 60.0));
            cv.circle(px, py, 9.0, Rgb::WHITE, 0.95);
            cv.stroke_circle(px, py, 9.0, 2.0, Rgb::BLACK, 0.6);
            cv.text_c(name, cx, cy + r + 16.0, 14.0, Rgb::grey(0.8), 1.0);
        }

        // RGB parade from the graded viewer pixels
        let (sx, sy, sw, sh) = (1420.0, 790.0, 480.0, 260.0);
        cv.rect(sx, sy, sw, sh, Rgb::hex(0x0C0D0F), 1.0);
        for i in 1..4 {
            cv.line(sx, sy + sh * i as f32 / 4.0, sx + sw, sy + sh * i as f32 / 4.0, 1.0, Rgb::grey(0.3), 0.5);
        }
        let (dx0, dy0, dx1, dy1) = rect;
        let (scx0, scy0, scx1, scy1) = cv.device_rect(sx + 4.0, sy + 4.0, sw - 8.0, sh - 8.0);
        let w = cv.pm.width() as usize;
        let third = (scx1 - scx0) / 3;
        let step = ((dx1 - dx0) / 160).max(1);
        let data = cv.pm.data().to_vec();
        let out = cv.pm.data_mut();
        for y in (dy0..dy1).step_by(step) {
            for x in (dx0..dx1).step_by(step) {
                let i = (y * w + x) * 4;
                let fx = (x - dx0) as f32 / (dx1 - dx0).max(1) as f32;
                for ch in 0..3 {
                    let val = data[i + ch] as f32 / 255.0;
                    let px = scx0 + ch * third + (fx * (third as f32 - 1.0)) as usize;
                    let py = scy1 - 1 - (val * (scy1 - scy0 - 1) as f32) as usize;
                    let o = (py * w + px) * 4;
                    out[o + ch] = out[o + ch].saturating_add(70);
                    out[o + (ch + 1) % 3] = out[o + (ch + 1) % 3].saturating_add(8);
                    out[o + (ch + 2) % 3] = out[o + (ch + 2) % 3].saturating_add(8);
                }
            }
        }
        cv.text("PARADE", sx, sy - 20.0, 12.0, Rgb::grey(0.6), 1.0);
        cv.text_r(&format!("{:04}", 1001 + frame), 1880.0, 30.0, 16.0, Rgb::grey(0.7), 1.0);
        let _ = fps;
    }
}

fn t_sin(u: f32, i: usize) -> f32 {
    (u * TAU + i as f32).sin()
}

/// Cheap shot thumbnail: sky / ridge / ground bands in the shot's palette.
fn thumb(cv: &mut Canvas, s: &ShotScene, x: f32, y: f32, w: f32, h: f32) {
    let (sky, far, ground) = s.thumb_colors();
    cv.rect(x, y, w, h, sky, 1.0);
    cv.polygon(&[(x, y + h * 0.62), (x + w * 0.3, y + h * 0.35), (x + w * 0.55, y + h * 0.55), (x + w * 0.8, y + h * 0.3), (x + w, y + h * 0.5), (x + w, y + h), (x, y + h)], far, 1.0);
    cv.rect(x, y + h * 0.72, w, h * 0.28, ground, 1.0);
}
