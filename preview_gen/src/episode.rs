//! Episode previews: Script → Voice Over → Delivery.

use crate::gfx::*;
use crate::scene::{ShotScene, Style};

const LOCATIONS: [&str; 6] = ["MOUNTAIN PASS", "OLD MINE", "RAILROAD", "LAGOON", "RIDGE CAMP", "VALLEY FLOOR"];
const TIMES: [&str; 4] = ["DAY", "NIGHT", "DUSK", "DAWN"];
const NAMES: [&str; 5] = ["PACO", "NINA", "ROCCO", "OLD MINER", "NARRATOR"];

enum Line {
    Title(String),
    Heading(String),
    Action(Vec<f32>),
    Character(String),
    Paren(Vec<f32>),
    Dialogue(Vec<f32>),
    Transition(&'static str),
    Gap,
}

struct VoClip {
    track: usize,
    start: f32,
    dur: f32,
    seed: u64,
}

pub struct EpisodeCtx {
    pub label: String,
    project: String,
    number: usize,
    script: Vec<Line>,
    highlight: usize,
    revised: Vec<usize>,
    cast: Vec<&'static str>,
    clips: Vec<VoClip>,
    runtime: (u32, u32, u32),
    hero: ShotScene,
}

fn word_line(r: &mut Rng, width: f32, fill: f32) -> Vec<f32> {
    let mut out = Vec::new();
    let target = width * fill;
    let mut used = 0.0;
    loop {
        let w = r.range(20.0, 88.0);
        if used + w > target {
            break;
        }
        out.push(w);
        used += w + 12.0;
    }
    out
}

impl EpisodeCtx {
    pub fn new(global_seed: u64, number: usize, label: &str, project: &str, duration: f32) -> Self {
        let seed = hash_str(global_seed ^ 0xE91, label);
        let mut r = Rng::new(seed);
        let mut cast: Vec<&'static str> = Vec::new();
        while cast.len() < 3 {
            let n = *r.pick(&NAMES);
            if !cast.contains(&n) {
                cast.push(n);
            }
        }

        let mut script = vec![Line::Title(project.to_uppercase()), Line::Title(format!("EPISODE {:02}", number + 1)), Line::Gap, Line::Gap];
        let mut highlight = 0;
        let mut revised = Vec::new();
        for scene in 0..3 {
            let ie = if r.chance(0.7) { "EXT." } else { "INT." };
            script.push(Line::Heading(format!("{ie} {} - {}", r.pick(&LOCATIONS), r.pick(&TIMES))));
            script.push(Line::Gap);
            let n = 2 + r.below(3);
            for i in 0..n {
                let fill = if i + 1 == n { r.range(0.3, 0.7) } else { r.range(0.9, 1.0) };
                script.push(Line::Action(word_line(&mut r, 680.0, fill)));
            }
            script.push(Line::Gap);
            for d in 0..2 {
                script.push(Line::Character(r.pick(&cast).to_string()));
                if r.chance(0.35) {
                    script.push(Line::Paren(word_line(&mut r, 200.0, 0.9)));
                }
                if scene == 1 && d == 0 {
                    highlight = script.len();
                }
                if r.chance(0.3) {
                    revised.push(script.len());
                }
                for _ in 0..(1 + r.below(3)) {
                    let fill = r.range(0.6, 1.0);
                    script.push(Line::Dialogue(word_line(&mut r, 380.0, fill)));
                }
                script.push(Line::Gap);
            }
            script.push(Line::Transition(if r.chance(0.7) { "CUT TO:" } else { "DISSOLVE TO:" }));
            script.push(Line::Gap);
        }

        let mut clips = Vec::new();
        for track in 0..4 {
            let mut cursor = r.range(0.0, 0.8);
            while cursor < 8.0 {
                let dur = r.range(0.8, 2.2);
                // the record track is left empty from 2s onward: that's the take being recorded now
                if !(track == 0 && cursor + dur > 2.0) {
                    clips.push(VoClip { track, start: cursor, dur, seed: r.next() });
                }
                cursor += dur + r.range(0.3, 1.5);
            }
        }
        clips.push(VoClip { track: 0, start: 2.0, dur: 0.0, seed: r.next() });

        EpisodeCtx {
            label: label.to_string(),
            project: project.to_uppercase(),
            number,
            script,
            highlight,
            revised,
            cast,
            clips,
            runtime: (20 + r.below(4) as u32, r.below(60) as u32, r.below(24) as u32),
            hero: ShotScene::new(global_seed, label, "SQ00000", "SH00000", duration),
        }
    }

    // ── Script: screenplay page in a writing app, scrolling ────────────────
    pub fn draw_script(&self, cv: &mut Canvas, t: f32) {
        let ink = Rgb::hex(0x1E1E1E);
        cv.clear(Rgb::hex(0x3A3C41));

        let x0 = 520.0;
        let top = 90.0 - ease(remap(t, 0.15, 1.9)) * 330.0;
        let page_h = self.script.len() as f32 * 34.0 + 200.0;
        cv.rect(x0 + 10.0, top + 12.0, 900.0, page_h, Rgb::BLACK, 0.35);
        cv.rect(x0, top, 900.0, page_h, Rgb::hex(0xFDFDFB), 1.0);
        cv.text(&format!("{} - {} - DRAFT 3", self.project, self.label), x0 + 60.0, top + 40.0, 12.0, ink, 0.5);
        cv.text_r(&format!("{}.", self.number + 1), x0 + 840.0, top + 40.0, 14.0, ink, 0.7);

        for (i, line) in self.script.iter().enumerate() {
            let y = top + 110.0 + i as f32 * 34.0;
            if !(-40.0..VH + 40.0).contains(&y) {
                continue;
            }
            let bars = |cv: &mut Canvas, x: f32, ws: &[f32]| {
                let mut cx = x;
                for w in ws {
                    cv.rrect(cx, y + 3.0, *w, 11.0, 3.0, ink, 0.62);
                    cx += w + 12.0;
                }
                cx - x
            };
            if i == self.highlight {
                // the highlighter sweeps over the next dialogue line
                if let Some(Line::Dialogue(ws)) = self.script.get(i) {
                    let w: f32 = ws.iter().sum::<f32>() + 12.0 * ws.len() as f32;
                    cv.rect(x0 + 245.0, y - 2.0, w * smooth(remap(t, 0.5, 1.3)), 22.0, Rgb::hex(0xFFE45C), 0.6);
                }
            }
            if self.revised.contains(&i) {
                cv.text("*", x0 + 860.0, y, 16.0, Rgb::hex(0xC0392B), 1.0);
            }
            match line {
                Line::Title(s) => cv.text_w(s, x0 + 450.0 - Canvas::text_width(s, 20.0) / 2.0, y, 20.0, 3.0, ink, 1.0),
                Line::Heading(s) => cv.text_w(s, x0 + 110.0, y, 15.0, 2.6, ink, 1.0),
                Line::Action(ws) => {
                    bars(cv, x0 + 110.0, ws);
                }
                Line::Character(s) => cv.text(s, x0 + 380.0, y, 15.0, ink, 1.0),
                Line::Paren(ws) => {
                    cv.text("(", x0 + 300.0, y, 15.0, ink, 0.8);
                    let w = bars(cv, x0 + 316.0, ws);
                    cv.text(")", x0 + 316.0 + w, y, 15.0, ink, 0.8);
                }
                Line::Dialogue(ws) => {
                    bars(cv, x0 + 250.0, ws);
                }
                Line::Transition(s) => cv.text_r(s, x0 + 790.0, y, 15.0, ink, 1.0),
                Line::Gap => {}
            }
        }
        // caret blinking at the end of the highlighted line
        if (t * 2.5).fract() < 0.6 {
            let y = top + 110.0 + self.highlight as f32 * 34.0;
            cv.rect(x0 + 650.0, y - 4.0, 3.0, 26.0, Rgb::hex(0x2E86C1), 1.0);
        }
        // app chrome drawn last so the page scrolls underneath it
        cv.rect(0.0, 0.0, VW, 48.0, Rgb::hex(0x1F2023), 1.0);
        cv.text(&format!("SCRIPT  -  {}_{}_DRAFT3.FDX", self.project.replace(' ', "_"), self.label), 24.0, 16.0, 16.0, Rgb::grey(0.75), 1.0);
        cv.rect(0.0, 48.0, 70.0, VH - 48.0, Rgb::hex(0x2A2B2F), 1.0);
        for i in 0..6 {
            cv.rrect(20.0, 80.0 + i as f32 * 56.0, 30.0, 30.0, 6.0, Rgb::grey(0.45), 0.6);
        }
    }

    // ── Voice Over: recording session in a DAW ─────────────────────────────
    pub fn draw_voice_over(&self, cv: &mut Canvas, t: f32) {
        let (tx0, tx1, span) = (300.0, 1880.0, 8.0);
        let tx = |s: f32| tx0 + (tx1 - tx0) * s / span;
        let play = 2.0 + t;
        cv.clear(Rgb::hex(0x1E1F23));
        cv.rect(0.0, 0.0, VW, 96.0, Rgb::hex(0x16171A), 1.0);
        let fr = ((play * 24.0) as u32) % 24;
        cv.text_w(&format!("00:00:{:02}:{:02}", play as u32, fr), 40.0, 26.0, 40.0, 4.0, Rgb::hex(0x7CFC9A), 1.0);
        let blink = 0.55 + 0.45 * (t * 6.0).sin();
        cv.circle(560.0, 48.0, 18.0, Rgb::hex(0xE53935), blink);
        cv.text("REC", 590.0, 38.0, 20.0, Rgb::hex(0xE53935), blink);
        for (i, sym) in ["<<", ">", ">>"].iter().enumerate() {
            cv.rrect(700.0 + i as f32 * 70.0, 28.0, 56.0, 40.0, 6.0, Rgb::grey(0.25), 1.0);
            cv.text_c(sym, 728.0 + i as f32 * 70.0, 39.0, 18.0, Rgb::grey(0.8), 1.0);
        }
        cv.text_r(&format!("VO SESSION - {} {}", self.project, self.label), 1880.0, 38.0, 20.0, Rgb::grey(0.75), 1.0);

        // ruler
        cv.rect(tx0, 104.0, tx1 - tx0, 36.0, Rgb::hex(0x26282D), 1.0);
        for i in 0..=(span * 4.0) as i32 {
            let s = i as f32 / 4.0;
            let major = i % 4 == 0;
            cv.line(tx(s), if major { 110.0 } else { 126.0 }, tx(s), 140.0, 1.5, Rgb::grey(0.55), 1.0);
            if major {
                cv.text(&format!("{:02}:{:02}", 0, s as u32), tx(s) + 6.0, 112.0, 12.0, Rgb::grey(0.7), 1.0);
            }
        }

        let track_names: Vec<String> = self.cast.iter().map(|s| s.to_string()).chain(std::iter::once("SFX GUIDE".to_string())).collect();
        let colors = [Rgb::hex(0xE05A47), Rgb::hex(0x4A90D9), Rgb::hex(0x58B368), Rgb::hex(0xB48AD6)];
        for (ti, name) in track_names.iter().enumerate() {
            let y = 160.0 + ti as f32 * 180.0;
            let h = 160.0;
            cv.rect(20.0, y, 260.0, h, Rgb::hex(0x2A2C31), 1.0);
            cv.rect(20.0, y, 8.0, h, colors[ti], 1.0);
            cv.text(name, 44.0, y + 20.0, 18.0, Rgb::grey(0.9), 1.0);
            for (k, b) in ["M", "S", "R"].iter().enumerate() {
                let on = ti == 0 && *b == "R";
                cv.rrect(44.0 + k as f32 * 46.0, y + 60.0, 36.0, 30.0, 4.0, if on { Rgb::hex(0xE53935) } else { Rgb::grey(0.3) }, 1.0);
                cv.text_c(b, 62.0 + k as f32 * 46.0, y + 68.0, 14.0, Rgb::WHITE, 0.9);
            }
            cv.rect(tx0, y, tx1 - tx0, h, Rgb::hex(0x24262B), 1.0);

            let mut level = 0.0;
            for c in self.clips.iter().filter(|c| c.track == ti) {
                let recording = c.dur == 0.0;
                let end = if recording { play } else { c.start + c.dur };
                let (x0, x1) = (tx(c.start), tx(end).min(tx1));
                if x1 <= x0 + 2.0 {
                    continue;
                }
                let col = if recording { Rgb::hex(0xE53935) } else { colors[ti] };
                cv.rrect(x0, y + 6.0, x1 - x0, h - 12.0, 6.0, col, 0.28);
                cv.stroke_rrect(x0, y + 6.0, x1 - x0, h - 12.0, 6.0, 1.5, col, 0.9);
                cv.text(&format!("{}_TK{}", name.replace(' ', "_"), 1 + c.seed % 7), x0 + 10.0, y + 14.0, 12.0, Rgb::grey(0.9), 0.9);
                let mid = y + h / 2.0 + 10.0;
                let mut top = Vec::new();
                let mut bot = Vec::new();
                let mut x = x0;
                while x <= x1 {
                    let s = c.start + (x - x0) / (tx1 - tx0) * span;
                    let e = speech_env(c.seed, s - c.start) * (h * 0.36);
                    top.push((x, mid - e));
                    bot.push((x, mid + e * 0.95));
                    x += 3.0;
                }
                top.extend(bot.into_iter().rev());
                cv.polygon(&top, col.lerp(Rgb::WHITE, 0.35), 0.9);
                if (c.start..end).contains(&play) || recording {
                    level = speech_env(c.seed, play - c.start);
                }
            }
            // meter
            let (mx, mh) = (240.0, h - 20.0);
            if let Some(p) = rect_path(mx, y + 10.0, 24.0, mh) {
                cv.fill_linear_stops(&p, (0.0, y + 10.0), (0.0, y + 10.0 + mh), &[(0.0, Rgb::hex(0xE53935), 1.0), (0.25, Rgb::hex(0xF4D03F), 1.0), (1.0, Rgb::hex(0x58D68D), 1.0)]);
            }
            cv.rect(mx, y + 10.0, 24.0, mh * (1.0 - level.min(1.0)), Rgb::hex(0x1A1B1E), 1.0);
        }
        // playhead
        let px = tx(play);
        cv.line(px, 104.0, px, 880.0, 2.0, Rgb::WHITE, 0.9);
        cv.polygon(&[(px - 10.0, 104.0), (px + 10.0, 104.0), (px, 120.0)], Rgb::WHITE, 0.9);
        cv.text("INPUT  MIC 1  48KHZ / 24BIT  -18 DBFS", 40.0, 1030.0, 16.0, Rgb::grey(0.6), 1.0);
    }

    // ── Delivery: QC + slate + bars + leader countdown ─────────────────────
    pub fn draw_delivery(&self, cv: &mut Canvas, t: f32, frame: u32) {
        let grey = Rgb::grey(0.8);
        cv.clear(Rgb::hex(0x0E0F11));
        let (vx, vy, vw, vh) = (80.0, 80.0, 1040.0, 585.0);
        cv.save();
        cv.translate(vx, vy);
        cv.scale(vw / VW, vh / VH);
        cv.clip_rect(0.0, 0.0, VW, VH);
        self.hero.draw_at(cv, Style::Comp, t / self.hero.duration.max(0.1), t, 1001 + frame, false, 0);
        cv.restore();
        cv.stroke_rect(vx, vy, vw, vh, 2.0, Rgb::grey(0.35), 1.0);
        let ff = frame % 24;
        cv.text(&format!("TC 01:00:00:{ff:02}"), vx, vy + vh + 20.0, 18.0, Rgb::hex(0x7CFC9A), 1.0);
        cv.text_r(&format!("{}_{}_MASTER_V001.MOV", self.project.replace(' ', "_"), self.label), vx + vw, vy + vh + 20.0, 16.0, grey, 0.8);

        // SMPTE-style bars
        let (bx, by, bw, bh) = (80.0, 730.0, 1040.0, 290.0);
        let bars = [
            Rgb::grey(0.75), Rgb::new(0.75, 0.75, 0.0), Rgb::new(0.0, 0.75, 0.75), Rgb::new(0.0, 0.75, 0.0),
            Rgb::new(0.75, 0.0, 0.75), Rgb::new(0.75, 0.0, 0.0), Rgb::new(0.0, 0.0, 0.75),
        ];
        let rev = [Rgb::new(0.0, 0.0, 0.75), Rgb::BLACK, Rgb::new(0.75, 0.0, 0.75), Rgb::BLACK, Rgb::new(0.0, 0.75, 0.75), Rgb::BLACK, Rgb::grey(0.75)];
        let cw = bw / 7.0;
        for i in 0..7 {
            cv.rect(bx + i as f32 * cw, by, cw + 0.5, bh * 0.67, bars[i], 1.0);
            cv.rect(bx + i as f32 * cw, by + bh * 0.67, cw + 0.5, bh * 0.08, rev[i], 1.0);
        }
        let low = [(Rgb::hex(0x00214C), 1.25), (Rgb::WHITE, 1.25), (Rgb::hex(0x32006A), 1.25), (Rgb::BLACK, 1.25), (Rgb::grey(0.035), 0.33), (Rgb::BLACK, 0.34), (Rgb::grey(0.075), 0.33), (Rgb::BLACK, 1.0)];
        let mut x = bx;
        for (c, w) in low {
            cv.rect(x, by + bh * 0.75, w * cw + 0.5, bh * 0.25, c, 1.0);
            x += w * cw;
        }

        // metadata
        let (ix, iy) = (1200.0, 90.0);
        cv.text_w("DELIVERY", ix, iy, 40.0, 4.0, Rgb::WHITE, 1.0);
        let (h, m, s) = self.runtime;
        let rows = [
            ("PROJECT", self.project.clone()),
            ("EPISODE", format!("{} / EP {:02}", self.label, self.number + 1)),
            ("FORMAT", "1920X1080  24 FPS".to_string()),
            ("CODEC", "PRORES 422 HQ".to_string()),
            ("AUDIO", "5.1 + STEREO".to_string()),
            ("LOUDNESS", "-24 LKFS".to_string()),
            ("DURATION", format!("00:{h:02}:{m:02}:{s:02}")),
        ];
        for (i, (k, v)) in rows.iter().enumerate() {
            let y = iy + 80.0 + i as f32 * 42.0;
            cv.text(k, ix, y, 18.0, Rgb::grey(0.55), 1.0);
            cv.text(v, ix + 190.0, y, 18.0, grey, 1.0);
        }
        let checks = ["VIDEO LEVELS", "AUDIO LOUDNESS", "SUBTITLES", "PACKAGE + MD5"];
        let done = 1 + (t * 2.0) as usize;
        for (i, name) in checks.iter().enumerate() {
            let y = 510.0 + i as f32 * 46.0;
            cv.stroke_rrect(ix, y - 4.0, 28.0, 28.0, 4.0, 2.0, grey, 0.9);
            if i < done {
                cv.polyline(&[(ix + 5.0, y + 10.0), (ix + 12.0, y + 18.0), (ix + 26.0, y - 2.0)], 4.0, Rgb::hex(0x58D68D), 1.0);
            }
            cv.text(name, ix + 46.0, y + 2.0, 18.0, if i < done { grey } else { Rgb::grey(0.45) }, 1.0);
        }

        // leader countdown
        let (cx, cy, r) = (1520.0, 860.0, 150.0);
        cv.circle(cx, cy, r, Rgb::grey(0.22), 1.0);
        let sweep = t.fract() * 360.0;
        let mut wedge = vec![(cx, cy)];
        let mut a = -90.0f32;
        while a <= -90.0 + sweep {
            wedge.push((cx + a.to_radians().cos() * r, cy + a.to_radians().sin() * r));
            a += 4.0;
        }
        if wedge.len() > 2 {
            cv.polygon(&wedge, Rgb::grey(0.45), 1.0);
        }
        for rr in [r, r * 0.8] {
            cv.stroke_circle(cx, cy, rr, 3.0, Rgb::grey(0.85), 1.0);
        }
        cv.line(cx - r - 30.0, cy, cx + r + 30.0, cy, 2.0, Rgb::grey(0.85), 1.0);
        cv.line(cx, cy - r - 30.0, cx, cy + r + 30.0, 2.0, Rgb::grey(0.85), 1.0);
        let n = 2 - (t as i32).min(1);
        cv.text_w(&n.to_string(), cx - 45.0, cy - 75.0, 150.0, 14.0, Rgb::WHITE, 0.95);
    }
}

/// Speech-like amplitude envelope: syllable bursts at ~5Hz with pauses.
fn speech_env(seed: u64, s: f32) -> f32 {
    if s < 0.0 {
        return 0.0;
    }
    let k = s * 5.0;
    let idx = k.floor() as u64;
    let f = k.fract();
    let amp = if hashf(seed, idx + 999) < 0.15 { 0.05 } else { 0.4 + 0.6 * hashf(seed, idx) };
    let bump = (PI * f).sin().powf(1.5);
    let n = hashf(seed, (s * 400.0) as u64 + 77);
    (amp * bump * (0.55 + 0.45 * n)).max(0.02)
}
