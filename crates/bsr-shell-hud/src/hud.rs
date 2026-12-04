//! web/hud.js's in-world HUD (and text-atlas.js): score, accuracy, combo, misses, FC accuracy, multiplier and ring,
//! energy bar, fps, the PAUSED / THE END title and the RESTART SONG panel, laid out in the Teko-Bold MSDF font as
//! A-Frame does (layout-bmfont-text, centered) into overlay quads (28 floats each, world space, Unity axes).

use std::collections::HashMap;

use bsr_shell_core::json::{self, js_number, js_to_fixed, Json};

/// The overlay's RGBA atlas: the HUD's MSDF font at (0, 0), the flying effects' sprites at (512, 0), the game's
/// Teko-Medium SDF at (0, 512).
pub const ATLAS_W: usize = 1024;
pub const ATLAS_H: usize = 1024;

pub struct Atlas {
    pub rgba: Vec<u8>,
    /// Changed since the last upload.
    pub dirty: bool,
}

impl Default for Atlas {
    fn default() -> Atlas {
        Atlas { rgba: vec![0; ATLAS_W * ATLAS_H * 4], dirty: false }
    }
}

impl Atlas {
    /// Copies `rgba` (w x h) to (x, y).
    pub fn put(&mut self, x: usize, y: usize, w: usize, h: usize, rgba: &[u8]) {
        for row in 0..h {
            let at = ((y + row) * ATLAS_W + x) * 4;
            self.rgba[at..at + w * 4].copy_from_slice(&rgba[row * w * 4..(row + 1) * w * 4]);
        }
        self.dirty = true;
    }
}

const WRAP: f64 = 40.0;

/// A-Frame text's metres per font unit.
fn text_scale(width: f64, wrap_count: f64, width_factor: f64) -> f64 {
    width / ((0.5 + wrap_count) * width_factor)
}

/// '#rrggbb' or '#rgb' -> 0..1.
fn rgb(hex: &str) -> [f64; 3] {
    let s = hex.trim_start_matches('#');
    let n: String = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect() } else { s.to_owned() };
    [0, 2, 4].map(|i| json::js_parse_int(n.get(i..i + 2).unwrap_or(""), 16) / 255.0)
}

/// score-texts.js animation__fadein: 250 ms delay, 750 ms easeInOutCubic.
fn fade_in(ms: f64) -> f64 {
    let t = ((ms - 250.0) / 750.0).max(0.0).min(1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powf(3.0) / 2.0
    }
}

#[derive(Clone, Copy, Debug)]
struct MGlyph {
    id: f64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    xoffset: f64,
    yoffset: f64,
    xadvance: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DomText {
    /// Per glyph: its atlas [x, y] and its quad [u, v, w, h] in font units (v up).
    pub quads: Vec<([f64; 2], [f64; 4])>,
    /// [u0, v0, u1, v1].
    pub bounds: [f64; 4],
    /// Metres per font unit.
    pub unit: f64,
}

pub struct MsdfFont {
    glyphs: HashMap<u32, MGlyph>,
    kern: HashMap<i64, f64>,
    width_factor: f64,
    line_height: f64,
    base: f64,
    scale_w: f64,
    scale_h: f64,
}

#[derive(Clone, Copy, Debug)]
struct MQuad {
    g: MGlyph,
    u: f64,
    v: f64,
    w: f64,
    h: f64,
}

impl MsdfFont {
    /// UVs over the shared atlas, the font at its top-left.
    pub fn from_json(text: &str) -> Result<MsdfFont, String> {
        let j = json::parse(text)?;
        let n = |v: &Json, k: &str| v.get(k).and_then(Json::as_f64).unwrap_or(f64::NAN);
        let mut glyphs = HashMap::new();
        let mut digits = Vec::new();
        for c in j.get("chars").and_then(Json::as_array).unwrap_or(&[]) {
            let g = MGlyph { id: n(c, "id"), x: n(c, "x"), y: n(c, "y"), width: n(c, "width"), height: n(c, "height"), xoffset: n(c, "xoffset"), yoffset: n(c, "yoffset"), xadvance: n(c, "xadvance") };
            if (48.0..=57.0).contains(&g.id) {
                digits.push(g.xadvance);
            }
            glyphs.insert(g.id as u32, g);
        }
        let mut kern = HashMap::new();
        for k in j.get("kernings").and_then(Json::as_array).unwrap_or(&[]) {
            kern.insert((n(k, "first") * 65536.0 + n(k, "second")) as i64, n(k, "amount"));
        }
        let common = j.get("common").cloned().unwrap_or(Json::Null);
        let width_factor = digits.iter().fold(0.0, |s, x| s + x) / digits.len() as f64;
        Ok(MsdfFont { glyphs, kern, width_factor, line_height: n(&common, "lineHeight"), base: n(&common, "base"), scale_w: ATLAS_W as f64, scale_h: ATLAS_H as f64 })
    }

    /// The layout of hud.js's DOM text items (the loading text, the gesture prompt).
    pub fn dom_text(&self, text: &str, width: f64, wrap_count: f64, letter_spacing: f64) -> DomText {
        let quads: Vec<([f64; 2], [f64; 4])> = self.layout(text, letter_spacing, self.line_height).iter().map(|q| ([q.g.x, q.g.y], [q.u, q.v, q.w, q.h])).collect();
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for (_, q) in &quads {
            b = [b[0].min(q[0]), b[1].min(q[1] - q[3]), b[2].max(q[0] + q[2]), b[3].max(q[1])];
        }
        let bounds = if quads.is_empty() { [0.0, 0.0, 1.0, 1.0] } else { b };
        DomText { quads, bounds, unit: text_scale(width, wrap_count, self.width_factor) }
    }

    /// layout-bmfont-text (no wrapping) and A-Frame's anchoring, in font units (u right, v up).
    fn layout(&self, text: &str, letter_spacing: f64, line_height: f64) -> Vec<MQuad> {
        struct Ln {
            items: Vec<(MGlyph, f64)>,
            width: f64,
        }
        let lines: Vec<Ln> = text
            .split('\n')
            .map(|line| {
                let (mut pen, mut width) = (0.0, 0.0);
                let mut last: Option<MGlyph> = None;
                let mut items = Vec::new();
                for ch in line.chars() {
                    let Some(g) = self.glyphs.get(&(ch as u32)).copied() else { continue };
                    if let Some(l) = last {
                        let k = self.kern.get(&((l.id * 65536.0 + g.id) as i64)).copied().unwrap_or(0.0);
                        pen += if k.is_nan() { 0.0 } else { k };
                    }
                    items.push((g, pen));
                    width = pen + g.width + g.xoffset;
                    pen += g.xadvance + letter_spacing;
                    last = Some(g);
                }
                Ln { items, width }
            })
            .collect();
        let max_width = lines.iter().fold(0.0f64, |m, l| m.max(l.width));
        let descender = line_height - self.base;
        let height = line_height * lines.len() as f64 - descender;
        let mut quads = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let shift = (max_width - line.width) / 2.0;
            for &(g, x) in &line.items {
                let u = -max_width / 2.0 + shift + x + g.xoffset;
                let v = height / 2.0 - i as f64 * line_height - g.yoffset;
                quads.push(MQuad { g, u, v, w: g.width, h: g.height });
            }
        }
        quads
    }
}

/// An item's anchor and right vector.
struct Frame {
    anchor: [f64; 3],
    right: [f64; 3],
}

impl Frame {
    #[allow(clippy::too_many_arguments)]
    fn quad(&self, o: &mut Vec<f64>, u: f64, v: f64, w: f64, h: f64, kind: f64, opacity: f64, uv: [f64; 4], color: [f64; 4], color2: [f64; 4], params: [f64; 4]) {
        let (a, r) = (self.anchor, self.right);
        o.extend_from_slice(&[a[0] + r[0] * u, a[1] + v, a[2] + r[2] * u, kind]);
        o.extend_from_slice(&[r[0] * w, 0.0, r[2] * w, opacity]);
        o.extend_from_slice(&[0.0, -h, 0.0, 0.0]);
        o.extend_from_slice(&uv);
        o.extend_from_slice(&color);
        o.extend_from_slice(&color2);
        o.extend_from_slice(&params);
    }
}

struct TextItem {
    pos: [f64; 3],
    rotates: bool,
    unit: f64,
    letter_spacing: f64,
    line_height: f64,
    color: &'static str,
    text: Option<String>,
    quads: Vec<MQuad>,
    visible: bool,
}

struct TextOpts {
    width: f64,
    scale: f64,
    wrap_count: f64,
    letter_spacing: f64,
    line_height: Option<f64>,
    rotates: bool,
}

const TEXT: TextOpts = TextOpts { width: 1.0, scale: 1.0, wrap_count: WRAP, letter_spacing: 0.0, line_height: None, rotates: true };

impl TextItem {
    fn new(font: &MsdfFont, pos: [f64; 3], o: TextOpts) -> TextItem {
        TextItem {
            pos,
            rotates: o.rotates,
            unit: text_scale(o.width, o.wrap_count, font.width_factor) * o.scale,
            letter_spacing: o.letter_spacing,
            line_height: o.line_height.filter(|v| *v != 0.0 && !v.is_nan()).unwrap_or(font.line_height),
            color: "#FAFAFA",
            text: None,
            quads: Vec::new(),
            visible: false,
        }
    }

    fn set_text(&mut self, font: &MsdfFont, text: &str) {
        if self.text.as_deref() == Some(text) {
            return;
        }
        self.text = Some(text.to_owned());
        self.quads = font.layout(text, self.letter_spacing, self.line_height);
    }

    fn emit(&self, font: &MsdfFont, out: &mut Vec<f64>, frame: &Frame, opacity: f64, dv: f64) {
        let c = rgb(self.color);
        for q in &self.quads {
            let g = q.g;
            let uv = [g.x / font.scale_w, g.y / font.scale_h, (g.x + g.width) / font.scale_w, (g.y + g.height) / font.scale_h];
            frame.quad(out, q.u * self.unit, q.v * self.unit - dv, q.w * self.unit, q.h * self.unit, 0.0, opacity, uv, [c[0], c[1], c[2], 1.0], [0.0; 4], [0.0; 4]);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HudUi {
    pub session: bool,
    pub preview: bool,
    pub paused: bool,
    pub finished: bool,
    pub fps: f64,
    pub replay_fps: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HudSettings {
    pub show_hud: bool,
    pub show_fps: bool,
}

pub struct Hud {
    font: MsdfFont,
    score: TextItem,
    fps: TextItem,
    misses: TextItem,
    combo: TextItem,
    accuracy: TextItem,
    fc_accuracy: TextItem,
    multiplier: TextItem,
    title: TextItem,
    button_label: TextItem,
    energy: f64,
    energy_visible: bool,
    /// (progress, target, from, since).
    ring: (f64, f64, f64, f64),
    ring_visible: bool,
    pub button_visible: bool,
    /// The RESTART SONG panel under the pointer (its border brightens).
    pub button_hover: bool,
    world_key: String,
    session_since: Option<f64>,
}

impl Hud {
    pub fn new(font_json: &str) -> Result<Hud, String> {
        let font = MsdfFont::from_json(font_json)?;
        let score = TextOpts { width: 4.0, letter_spacing: -2.0, ..TEXT };
        let big = || TextOpts { width: 1.0, scale: 5.0, letter_spacing: -2.0, line_height: Some(40.0), ..TEXT };
        let mut button_label = TextItem::new(&font, [0.0, 1.1, 2.0], TextOpts { width: 1.0, wrap_count: 17.0, letter_spacing: 1.0, ..TEXT });
        button_label.set_text(&font, "RESTART SONG");
        Ok(Hud {
            score: TextItem::new(&font, [1.8, 0.3, 4.0], TextOpts { ..score }),
            fps: TextItem::new(&font, [1.8, 2.0, 4.0], score),
            misses: TextItem::new(&font, [-1.8, 2.0, 4.0], big()),
            combo: TextItem::new(&font, [-1.8, 1.2, 4.0], big()),
            accuracy: TextItem::new(&font, [-1.8, 0.3, 4.0], TextOpts { line_height: None, ..big() }),
            fc_accuracy: TextItem::new(&font, [-1.8, 0.0, 4.0], TextOpts { width: 1.0, scale: 3.0, letter_spacing: -2.0, line_height: Some(40.0), ..TEXT }),
            multiplier: TextItem::new(&font, [1.8, 1.2, 4.0], TextOpts { width: 1.0, scale: 5.0, letter_spacing: -2.0, ..TEXT }),
            title: TextItem::new(&font, [0.0, 2.92, 2.29], TextOpts { width: 4.0, wrap_count: 17.0, letter_spacing: 1.0, rotates: false, ..TEXT }),
            button_label,
            energy: -1.0,
            energy_visible: false,
            ring: (0.0, 0.0, 0.0, 0.0),
            ring_visible: false,
            button_visible: false,
            button_hover: false,
            world_key: String::new(),
            session_since: None,
            font,
        })
    }

    /// Per frame after the player's: `score_hud` = Player.score_hud(), `camera` = Player.camera_state(), `now` in ms.
    /// Some(quads for Player.set_hud) when they changed.
    pub fn update(&mut self, ui: &HudUi, s: HudSettings, score_hud: &[f32], camera: &[f32], now: f64) -> Option<Vec<f32>> {
        let hud: Option<Vec<f64>> = (ui.session && !ui.preview).then(|| score_hud.iter().map(|&v| v as f64).collect());
        let show_hud = hud.as_ref().is_some_and(|h| !h.is_empty()) && s.show_hud;
        let font = &self.font;
        if show_hud {
            let hud = hud.unwrap();
            let misses = hud[6];
            let score = js_number((hud[0] + 0.5).floor());
            self.score.set_text(font, &group(&score));
            self.combo.set_text(font, &format!("COMBO\n{}", js_number(hud[4])));
            self.accuracy.set_text(font, &js_to_fixed(hud[7] * 100.0, 2));
            self.multiplier.set_text(font, &format!("{}x", js_number(hud[2])));
            self.misses.set_text(font, &format!("Misses\n{}", js_number(misses)));
            self.fc_accuracy.set_text(font, &format!("FC {}", js_to_fixed(hud[9] * 100.0, 2)));
            self.energy = (hud[8] * 1000.0 + 0.5).floor() / 1000.0;
            let p = if hud[2] >= 8.0 { 1.0 } else { hud[3] };
            if p != self.ring.1 {
                self.ring = (self.ring.0, p, self.ring.0, now);
            }
            self.misses.visible = misses > 0.0;
            self.fc_accuracy.visible = misses > 0.0;
        } else {
            self.misses.visible = false;
            self.fc_accuracy.visible = false;
        }
        for item in [&mut self.score, &mut self.combo, &mut self.accuracy, &mut self.multiplier] {
            item.visible = show_hud;
        }
        self.energy_visible = show_hud;
        self.ring_visible = show_hud;
        let (_, target, from, since) = self.ring;
        let a = ((now - since) / 100.0).min(1.0);
        self.ring.0 = from + (target - from) * a;
        self.fps.visible = ui.session && s.show_fps;
        if s.show_fps && ui.fps != 0.0 && !ui.fps.is_nan() {
            let t = if ui.preview { format!("FPS\nyour: {}", js_number(ui.fps)) } else { format!("FPS\nyour: {}\nreplay: {}", js_number(ui.fps), js_number(ui.replay_fps)) };
            self.fps.set_text(font, &t);
        }
        let title = if ui.finished { "THE END" } else if ui.paused { "PAUSED" } else { "" };
        if !title.is_empty() {
            self.title.set_text(font, title);
        }
        self.title.visible = !title.is_empty() && ui.session;
        self.button_visible = ui.finished;
        self.session_since = if ui.session { self.session_since.or(Some(now)) } else { None };
        self.emit_world(camera, now)
    }

    /// The session's texts have faded in.
    pub fn faded_in(&self, now: f64) -> bool {
        self.session_since.is_some_and(|s| fade_in(now - s) >= 1.0)
    }

    /// The items in hud.js's order; None when nothing changed.
    fn emit_world(&mut self, camera: &[f32], now: f64) -> Option<Vec<f32>> {
        let hud_yaw = camera.get(8).map_or(0.0, |&v| v as f64);
        let hud_yaw = if hud_yaw == 0.0 || hud_yaw.is_nan() { 0.0 } else { hud_yaw };
        let fade = self.session_since.map_or(0.0, |s| fade_in(now - s));
        let mut key = format!("{},{}", js_number(hud_yaw), js_number(fade));
        let text_key = |t: &TextItem| if t.visible { format!("|{}", t.text.as_deref().unwrap_or("null")) } else { "|-".into() };
        key += &text_key(&self.score);
        key += &text_key(&self.fps);
        key += &text_key(&self.misses);
        key += &text_key(&self.combo);
        key += &text_key(&self.accuracy);
        key += &text_key(&self.fc_accuracy);
        key += &if self.energy_visible { format!("|{}", js_number(self.energy)) } else { "|-".into() };
        key += &text_key(&self.multiplier);
        key += &if self.ring_visible { format!("|{}", js_number(self.ring.0)) } else { "|-".into() };
        key += &text_key(&self.title);
        key += if self.button_visible { if self.button_hover { "|h" } else { "|" } } else { "|-" };
        if key == self.world_key {
            return None;
        }
        self.world_key = key;
        let yaw = (hud_yaw * std::f64::consts::PI) / 180.0;
        // V8's Math.cos / sin are fdlibm's.
        let (c, s) = (libm::cos(yaw), libm::sin(yaw));
        let ry = |v: [f64; 3]| [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c];
        let frame = |pos: [f64; 3], rotates: bool| if rotates { Frame { anchor: ry(pos), right: ry([1.0, 0.0, 0.0]) } } else { Frame { anchor: pos, right: [1.0, 0.0, 0.0] } };
        let font = &self.font;
        let mut out: Vec<f64> = Vec::new();
        let text = |t: &TextItem, out: &mut Vec<f64>| {
            if t.visible {
                t.emit(font, out, &frame(t.pos, t.rotates), if t.rotates { fade } else { 1.0 }, 0.0);
            }
        };
        text(&self.score, &mut out);
        text(&self.fps, &mut out);
        text(&self.misses, &mut out);
        text(&self.combo, &mut out);
        text(&self.accuracy, &mut out);
        text(&self.fc_accuracy, &mut out);
        if self.energy_visible {
            // energy-bar.js: the filled part (1, e, e), the rest black.
            let f = frame([0.0, -0.2, 4.0], true);
            let e = self.energy.max(0.0).min(1.0);
            let w = 1.5;
            if e > 0.0 {
                f.quad(&mut out, -w / 2.0, 0.025, w * e, 0.05, 1.0, 1.0, [0.0; 4], [1.0, self.energy, self.energy, 1.0], [0.0; 4], [0.0; 4]);
            }
            if e < 1.0 {
                f.quad(&mut out, -w / 2.0 + w * e, 0.025, w * (1.0 - e), 0.05, 1.0, 1.0, [0.0; 4], [0.0, 0.0, 0.0, 1.0], [0.0; 4], [0.0; 4]);
            }
        }
        text(&self.multiplier, &mut out);
        if self.ring_visible && self.ring.0 > 0.0 {
            // multiplier-ring.js: fills clockwise from 9 o'clock.
            let f = frame([1.8, 1.37, 4.0], true);
            f.quad(&mut out, -0.25, 0.25, 0.5, 0.5, 2.0, 1.0, [0.0; 4], [136.0 / 255.0, 136.0 / 255.0, 170.0 / 255.0, 1.0], [0.0; 4], [0.7, self.ring.0.min(1.0), 0.0, 0.0]);
        }
        text(&self.title, &mut out);
        if self.button_visible {
            let f = frame([0.0, 1.1, 2.0], false);
            let b = if self.button_hover { rgb("#FAFAFA") } else { rgb("#CCCCCC") };
            f.quad(&mut out, -0.5, 0.135, 1.0, 0.27, 3.0, 1.0, [0.0; 4], [0.0, 0.0, 0.0, 0.6], [b[0], b[1], b[2], 1.0], [400.0, 108.0, 6.0, 20.0]);
            self.button_label.emit(font, &mut out, &f, 1.0, 0.08);
        }
        Some(out.into_iter().map(|v| v as f32).collect())
    }
}

/// /(\d)(?=(\d{3})+$)/g -> '$1 ': a space every three digits from the right.
fn group(digits: &str) -> String {
    let chars: Vec<char> = digits.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        out.push(c);
        let rest = &chars[i + 1..];
        if c.is_ascii_digit() && !rest.is_empty() && rest.len() % 3 == 0 && rest.iter().all(char::is_ascii_digit) {
            out.push(' ');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn groups() {
        assert_eq!(super::group("1234567"), "1 234 567");
        assert_eq!(super::group("123"), "123");
        assert_eq!(super::group("0"), "0");
    }
}
