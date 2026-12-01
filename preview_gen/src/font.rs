//! A tiny single-stroke vector font (caps, digits, a little punctuation),
//! so burnt-in labels, slates and HUDs need no font files at all.
//! Glyphs live on a 4x6 grid (y down); advance is 6 units.

use tiny_skia::PathBuilder;

use crate::gfx::{Canvas, Rgb};

fn glyph(c: char) -> &'static str {
    match c.to_ascii_uppercase() {
        'A' => "0,6 0,2 2,0 4,2 4,6|0,3.6 4,3.6",
        'B' => "0,0 0,6 3,6 4,5 4,4 3,3 0,3|0,0 3,0 4,1 4,2 3,3",
        'C' => "4,1 3,0 1,0 0,1 0,5 1,6 3,6 4,5",
        'D' => "0,0 0,6 2.5,6 4,4.5 4,1.5 2.5,0 0,0",
        'E' => "4,0 0,0 0,6 4,6|0,3 3,3",
        'F' => "4,0 0,0 0,6|0,3 3,3",
        'G' => "4,1 3,0 1,0 0,1 0,5 1,6 3,6 4,5 4,3.2 2.2,3.2",
        'H' => "0,0 0,6|4,0 4,6|0,3 4,3",
        'I' => "1,0 3,0|2,0 2,6|1,6 3,6",
        'J' => "4,0 4,5 3,6 1,6 0,5",
        'K' => "0,0 0,6|4,0 0,4|1.4,2.8 4,6",
        'L' => "0,0 0,6 4,6",
        'M' => "0,6 0,0 2,3.2 4,0 4,6",
        'N' => "0,6 0,0 4,6 4,0",
        'O' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0",
        'P' => "0,6 0,0 3,0 4,1 4,2 3,3 0,3",
        'Q' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0|2.6,4.6 4,6.2",
        'R' => "0,6 0,0 3,0 4,1 4,2 3,3 0,3|2,3 4,6",
        'S' => "4,1 3,0 1,0 0,1 0,2 1,3 3,3 4,4 4,5 3,6 1,6 0,5",
        'T' => "0,0 4,0|2,0 2,6",
        'U' => "0,0 0,5 1,6 3,6 4,5 4,0",
        'V' => "0,0 2,6 4,0",
        'W' => "0,0 1,6 2,3 3,6 4,0",
        'X' => "0,0 4,6|4,0 0,6",
        'Y' => "0,0 2,3 4,0|2,3 2,6",
        'Z' => "0,0 4,0 0,6 4,6",
        '0' => "1,0 3,0 4,1 4,5 3,6 1,6 0,5 0,1 1,0|3.4,1.2 0.6,4.8",
        '1' => "1,1.2 2,0 2,6|1,6 3,6",
        '2' => "0,1 1,0 3,0 4,1 4,2 0,6 4,6",
        '3' => "0,1 1,0 3,0 4,1 4,2 3,3 4,4 4,5 3,6 1,6 0,5|1.4,3 3,3",
        '4' => "3,6 3,0 0,4 4,4",
        '5' => "4,0 0,0 0,3 3,3 4,4 4,5 3,6 1,6 0,5",
        '6' => "3.6,0 1,0 0,1 0,5 1,6 3,6 4,5 4,4 3,3 0,3",
        '7' => "0,0 4,0 1.4,6",
        '8' => "1,3 0,2 0,1 1,0 3,0 4,1 4,2 3,3 1,3 0,4 0,5 1,6 3,6 4,5 4,4 3,3",
        '9' => "4,3 1,3 0,2 0,1 1,0 3,0 4,1 4,5 3,6 0.4,6",
        '-' => "1,3 3,3",
        '+' => "2,1.5 2,4.5|0.5,3 3.5,3",
        '=' => "0.5,2.2 3.5,2.2|0.5,3.8 3.5,3.8",
        ':' => "2,1.6 2,1.9|2,4.6 2,4.9",
        '.' => "2,5.6 2,5.9",
        ',' => "2.2,5.4 1.6,7",
        '/' => "3.6,0 0.4,6",
        '_' => "0,6.4 4,6.4",
        '#' => "1.3,0 1,6|3,0 2.7,6|0,2 4,2|0,4 4,4",
        '*' => "2,1 2,5|0.4,2 3.6,4|0.4,4 3.6,2",
        '(' => "2.6,0 1.6,1.5 1.6,4.5 2.6,6",
        ')' => "1.4,0 2.4,1.5 2.4,4.5 1.4,6",
        '\'' => "2,0 2,1.6",
        '"' => "1.2,0 1.2,1.6|2.8,0 2.8,1.6",
        '!' => "2,0 2,4|2,5.6 2,5.9",
        '?' => "0,1 1,0 3,0 4,1 4,2 2,3.4 2,4.2|2,5.6 2,5.9",
        '%' => "4,0 0,6|0.6,0.6 1,0.6|3,5.4 3.4,5.4",
        '>' => "0.5,1 3.5,3 0.5,5",
        '<' => "3.5,1 0.5,3 3.5,5",
        '|' => "2,-0.5 2,6.5",
        _ => "",
    }
}

impl Canvas {
    pub fn text_width(s: &str, size: f32) -> f32 {
        let n = s.chars().count() as f32;
        if n == 0.0 {
            0.0
        } else {
            (n * 6.0 - 2.0) * size / 6.0
        }
    }

    /// Draw text with its cap-top at `y`. `size` is the cap height.
    pub fn text_w(&mut self, s: &str, x: f32, y: f32, size: f32, weight: f32, c: Rgb, a: f32) {
        let k = size / 6.0;
        let mut pb = PathBuilder::new();
        let mut cx = x;
        for ch in s.chars() {
            for stroke in glyph(ch).split('|') {
                let mut first = true;
                for pt in stroke.split_whitespace() {
                    let mut it = pt.split(',');
                    let gx: f32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                    let gy: f32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
                    let (px, py) = (cx + gx * k, y + gy * k);
                    if first {
                        pb.move_to(px, py);
                        first = false;
                    } else {
                        pb.line_to(px, py);
                    }
                }
            }
            cx += 6.0 * k;
        }
        if let Some(p) = pb.finish() {
            self.stroke(&p, weight, c, a);
        }
    }

    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, c: Rgb, a: f32) {
        self.text_w(s, x, y, size, size * 0.12 + 0.8, c, a);
    }
    pub fn text_c(&mut self, s: &str, cx: f32, y: f32, size: f32, c: Rgb, a: f32) {
        self.text(s, cx - Canvas::text_width(s, size) / 2.0, y, size, c, a);
    }
    pub fn text_r(&mut self, s: &str, rx: f32, y: f32, size: f32, c: Rgb, a: f32) {
        self.text(s, rx - Canvas::text_width(s, size), y, size, c, a);
    }

    /// HUD-style label: white text with a soft drop shadow, readable on any
    /// background. `align`: -1 left, 0 centre, 1 right.
    pub fn label(&mut self, s: &str, x: f32, y: f32, size: f32, align: i8) {
        let w = Canvas::text_width(s, size);
        let x = match align {
            0 => x - w / 2.0,
            1 => x - w,
            _ => x,
        };
        let weight = size * 0.12 + 0.8;
        self.text_w(s, x + 2.0, y + 2.0, size, weight + 2.0, Rgb::BLACK, 0.45);
        self.text_w(s, x, y, size, weight, Rgb::WHITE, 0.92);
    }
}

/// "Greeked" text: rows of word-shaped bars, the way a layout reads at
/// thumbnail size. Returns the x where the bars ended.
pub fn greek(cv: &mut Canvas, x: f32, y_mid: f32, width: f32, seed: u64, c: Rgb, a: f32) -> f32 {
    let mut cx = x;
    let mut i = 0u64;
    loop {
        let w = 18.0 + 70.0 * crate::gfx::hashf(seed, i);
        if cx + w > x + width {
            break;
        }
        cv.rrect(cx, y_mid - 5.0, w, 10.0, 3.0, c, a);
        cx += w + 12.0;
        i += 1;
    }
    cx
}
