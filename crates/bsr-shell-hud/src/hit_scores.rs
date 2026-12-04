//! web/hit-scores.js (with arrow-glyphs.js and hit-scores-ui.js `resolve`): the flying score texts and the bad-cut /
//! miss effects of Player.hit_scores, laid out and animated in one of three looks: 'game' (the game's FlyingScoreEffect),
//! 'master' (the JS player's texts and colours), 'hsv' (a HitScoreVisualizer config). Seek-pure.

use std::collections::HashMap;

use crate::hsv::{self, Config, Details};
use crate::hud::{ATLAS_H, ATLAS_W};
use bsr_shell_core::json::Json;
use crate::tmp_text::{text_quads, Align, Glyph, TextOpts, TmpFont, TmpQuad, VAlign};

/// bsr-player HIT_SCORE_RECORD.
pub const REC: usize = 48;

type Key = [[f64; 4]; 3];
const SCORE_MOVE: [[f64; 4]; 3] = [[0.0, 0.0, 3.3401878, 3.3401878], [0.18576352, 0.62048507, 1.5404444, 1.5404444], [1.0, 1.0, 0.0, 0.0]];
const SCORE_FADE: [[f64; 4]; 4] = [[0.0, 0.0, 0.0, 0.0], [0.2, 1.0, 0.0, 0.0], [0.40029904, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]];
const SPRITE_MOVE: Key = [[0.0, 0.0, 4.5314064, 4.5314064], [0.15881044, 0.7196346, 1.0496378, 1.0496378], [1.0, 1.0, 0.0, 0.0]];
const SPRITE_FADE: Key = [[0.0, 0.0, 0.0, 0.0], [0.15138501, 1.0, 0.024424182, 0.024424182], [1.0, 0.0, 0.0, 0.0]];
const SCORE_DURATION: f64 = 0.7;
const SCORE_COLOR: [f64; 3] = [0.8, 0.8, 0.8];
const SPRITE_DURATION: f64 = 0.7;
const SPRITE_X_SPREAD: f64 = 2.0;
const SPRITE_Y: f64 = 1.3;
const SPRITE_Z: f64 = 14.0;

/// FlyingScoreEffect's TextMeshPro (Teko-Medium SDF).
pub fn score_text() -> TextOpts {
    TextOpts { font_size: 2.2, style: 3, character_spacing: -2.0, line_spacing: -10.0, align: Align::Center, v_align: VAlign::Capline, rect: [0.7, 0.7], offset: [-0.01, 0.0], rich_text: false, parse_ctrl: false }
}

/// HsvFlyingEffect's TextMeshPro.
pub fn hsv_text() -> TextOpts {
    TextOpts { font_size: 4.5, style: 3, character_spacing: 0.0, line_spacing: 0.0, align: Align::Center, v_align: VAlign::Capline, rect: [20.0, 5.0], offset: [0.0, 0.0], rich_text: true, parse_ctrl: true }
}

/// Unity's AnimationCurve.Evaluate (cubic Hermite per segment, clamped outside).
fn curve(keys: &[[f64; 4]], t: f64) -> f64 {
    if t <= keys[0][0] {
        return keys[0][1];
    }
    let last = keys[keys.len() - 1];
    if t >= last[0] {
        return last[1];
    }
    let mut i = 1;
    while keys[i][0] < t {
        i += 1;
    }
    let [t0, v0, _, o0] = keys[i - 1];
    let [t1, v1, i1, _] = keys[i];
    let dt = t1 - t0;
    let s = (t - t0) / dt;
    let s2 = s * s;
    let s3 = s2 * s;
    (2.0 * s3 - 3.0 * s2 + 1.0) * v0 + (s3 - 2.0 * s2 + s) * o0 * dt + (-2.0 * s3 + 3.0 * s2) * v1 + (s3 - s2) * i1 * dt
}

/// A stable 0..1 per effect for HSV's random pick.
fn hash01(n: f64, salt: u64) -> f64 {
    let mut x = ((n as i64 as u64).wrapping_mul(2654435761).wrapping_add(salt * 40503)) as u32;
    x ^= x >> 16;
    x = x.wrapping_mul(2246822507);
    x ^= x >> 13;
    x = x.wrapping_mul(3266489909);
    x ^= x >> 16;
    x as f64 / 4294967296.0
}

fn rot(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let [x, y, z, w] = q;
    let tx = 2.0 * (y * v[2] - z * v[1]);
    let ty = 2.0 * (z * v[0] - x * v[2]);
    let tz = 2.0 * (x * v[1] - y * v[0]);
    [v[0] + w * tx + (y * tz - z * ty), v[1] + w * ty + (z * tx - x * tz), v[2] + w * tz + (x * ty - y * tx)]
}

fn inv(q: [f64; 4]) -> [f64; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

#[derive(Clone, Debug)]
pub struct Rec {
    pub kind: &'static str,
    pub gameplay: &'static str,
    pub event: f64,
    pub spawn: f64,
    pub anim_start: f64,
    pub position: [f64; 3],
    pub rotation: [f64; 4],
    pub before: f64,
    pub center: f64,
    pub after: f64,
    pub after_spawn: f64,
    pub after_final: f64,
    pub finished: bool,
    pub finished_spawn: bool,
    pub definition: [f64; 6],
    pub cut_normal: [f64; 3],
    pub note_position: [f64; 3],
    pub cut_point: [f64; 3],
    pub saber_type_ok: bool,
    pub late: bool,
    pub ordinal: f64,
}

pub fn decode(a: &[f64], k: usize) -> Rec {
    let o = k * REC;
    let v3 = |i: usize| [a[o + i], a[o + i + 1], a[o + i + 2]];
    let pick = |v: f64, names: &[&'static str]| names.get(v as usize).copied().unwrap_or("");
    Rec {
        kind: pick(a[o], &["good", "bad", "miss", "bomb"]),
        gameplay: pick(a[o + 1], &["normal", "chainHead", "chainLink", "bomb"]),
        event: a[o + 2],
        spawn: a[o + 3],
        anim_start: a[o + 4],
        position: v3(5),
        rotation: [a[o + 8], a[o + 9], a[o + 10], a[o + 11]],
        before: a[o + 12],
        center: a[o + 13],
        after: a[o + 14],
        after_spawn: a[o + 15],
        after_final: a[o + 16],
        finished: a[o + 17] > 0.5,
        finished_spawn: a[o + 18] > 0.5,
        definition: [a[o + 19], a[o + 20], a[o + 21], a[o + 22], a[o + 23], a[o + 24]],
        cut_normal: v3(25),
        note_position: v3(28),
        cut_point: v3(31),
        saber_type_ok: a[o + 34] > 0.5,
        late: a[o + 41] > 0.5,
        ordinal: a[o + 42],
    }
}

#[derive(Clone, Debug)]
pub enum Look {
    Game,
    /// The JS player's texts, its judgments' colours.
    Master(Config),
    Hsv(Config),
}

/// The look for a selected id: 'game', 'master', 'hsv-default', 'hsv-vanilla', 'local:<id>' (hitScoreConfigs); others
/// (server configs) get the master look. `over`: a usable config that wins (?hsvConfig=, the replay player's).
pub fn resolve(selected: &str, local: &[Json], over: Option<&Config>) -> Look {
    if let Some(c) = over {
        return Look::Hsv(c.clone());
    }
    let master = || Look::Master(hsv::master_config());
    let from_json = |json: &Json| {
        let r = hsv::load_config(json);
        r.config.filter(|_| r.usable).map_or_else(master, Look::Hsv)
    };
    match selected {
        "game" => Look::Game,
        "hsv-default" => from_json(&hsv::write_config(&hsv::hsv_default_config())),
        "hsv-vanilla" => from_json(&hsv::write_config(&hsv::hsv_vanilla_config())),
        id if id.starts_with("local:") => {
            let found = local.iter().find(|l| l.get("id").map(|v| format!("local:{}", v.to_js_string())).as_deref() == Some(id));
            found.and_then(|l| l.get("config")).map_or_else(master, from_json)
        }
        _ => master(),
    }
}

/// An atlas rect and its world size (pixels / pixels-per-unit).
#[derive(Clone, Copy, Debug, Default)]
pub struct Sprite {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub size: [f64; 2],
}

/// The arrows HitScoreVisualizer's %d writes (code point, degrees): SDF glyphs built here, in a band beside the font's
/// atlas.
pub const ARROWS: [(u32, f64); 8] = [(0x2192, 0.0), (0x2197, 45.0), (0x2191, 90.0), (0x2196, 135.0), (0x2190, 180.0), (0x2199, 225.0), (0x2193, 270.0), (0x2198, 315.0)];
const CELL: usize = 66;
const COLS: usize = 4;
const RECT: f64 = 54.0;
const ADVANCE: f64 = 42.0;
const AXIS: f64 = 27.0;
const SHAPE: [[f64; 2]; 7] = [[-20.0, -4.5], [3.0, -4.5], [3.0, -15.0], [20.0, 0.0], [3.0, 15.0], [3.0, 4.5], [-20.0, 4.5]];
/// (x, y) in the font's atlas coordinates, w, h.
pub const ARROW_BAND: (f64, f64, usize, usize) = (520.0, -372.0, COLS * CELL, ARROWS.len().div_ceil(COLS) * CELL);

fn segment_distance(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).max(0.0).min(1.0);
    v8_hypot(px - ax - t * dx, py - ay - t * dy)
}

/// V8's Math.hypot: scaled by the largest, Kahan-summed squares.
fn v8_hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let max = a.max(b);
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut compensation) = (0.0f64, 0.0f64);
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

fn inside(px: f64, py: f64, poly: &[[f64; 2]]) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        if (yi > py) != (yj > py) && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi {
            c = !c;
        }
        j = i;
    }
    c
}

/// Adds the arrows to the font's glyphs; returns the band's SDF alpha (0.5 at the edge).
pub fn add_arrow_glyphs(font: &mut TmpFont) -> Vec<u8> {
    let gs = (if font.gradient_scale == 0.0 || font.gradient_scale.is_nan() { 6.0 } else { font.gradient_scale }) * 2.0;
    let (bx, by, bw, bh) = ARROW_BAND;
    let mut alpha = vec![0u8; bw * bh];
    for (k, &(code, deg)) in ARROWS.iter().enumerate() {
        let a = (deg * std::f64::consts::PI) / 180.0;
        let (c, s) = (libm::cos(a), libm::sin(a));
        let poly: Vec<[f64; 2]> = SHAPE.iter().map(|&[x, y]| [x * c - y * s, x * s + y * c]).collect();
        let cx0 = (k % COLS) * CELL;
        let cy0 = (k / COLS) * CELL;
        for y in 0..CELL {
            for x in 0..CELL {
                let px = x as f64 + 0.5 - CELL as f64 / 2.0;
                let py = CELL as f64 / 2.0 - (y as f64 + 0.5);
                let mut d = f64::INFINITY;
                let mut j = poly.len() - 1;
                for i in 0..poly.len() {
                    d = d.min(segment_distance(px, py, poly[j][0], poly[j][1], poly[i][0], poly[i][1]));
                    j = i;
                }
                if !inside(px, py, &poly) {
                    d = -d;
                }
                alpha[(cy0 + y) * bw + cx0 + x] = ((0.5 + d / gs).max(0.0).min(1.0) * 255.0 + 0.5).floor() as u8;
            }
        }
        let m = (CELL as f64 - RECT) / 2.0;
        font.glyphs.insert(code, Glyph { x: bx + cx0 as f64 + m, y: by + cy0 as f64 + m, w: RECT, h: RECT, bx: ADVANCE / 2.0 - RECT / 2.0, by: AXIS + RECT / 2.0, adv: ADVANCE, scale: 1.0 });
    }
    alpha
}

pub struct HitScores {
    pub font: TmpFont,
    /// missed, bad, line.
    pub sprites: [Sprite; 3],
    pub look: Look,
    cache: HashMap<String, Vec<TmpQuad>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInputs {
    /// Player.floor_type() (0: NoFloor).
    pub floor_type: i32,
    /// hitScoreItalics === false.
    pub italics_off: bool,
    /// The score's validContexts (master's golf inversion).
    pub context: Option<f64>,
}

impl HitScores {
    /// `font` goes at (0, 512) of the atlas, the sprites (pixel sizes: missed, bad, line) from (512, 0). Returns the
    /// arrows' SDF band to put in the atlas: (x, y, w, h, rgba).
    pub fn new(mut font: TmpFont, sprites: [(usize, usize); 3]) -> (HitScores, (usize, usize, usize, usize, Vec<u8>)) {
        font.atlas_x = 0.0;
        font.atlas_y = 512.0;
        let alpha = add_arrow_glyphs(&mut font);
        let (bx, by, bw, bh) = ARROW_BAND;
        let rgba: Vec<u8> = alpha.iter().flat_map(|&a| [255 - a, 255 - a, 255 - a, 255]).collect();
        let at = ((font.atlas_x + bx) as usize, (font.atlas_y + by) as usize);
        let mut placed = [Sprite::default(); 3];
        let mut x = 512.0;
        for (k, ((w, h), ppu)) in sprites.iter().zip([150.0, 100.0, 100.0]).enumerate() {
            let (w, h) = (*w as f64, *h as f64);
            placed[k] = Sprite { x, y: 0.0, w, h, size: [w / ppu, h / ppu] };
            x += w + 2.0;
        }
        (HitScores { font, sprites: placed, look: Look::Master(hsv::master_config()), cache: HashMap::new() }, (at.0, at.1, bw, bh, rgba))
    }

    pub fn set_look(&mut self, look: Look) {
        self.look = look;
        self.cache.clear();
    }

    /// `recs` = Player.hit_scores(time, 3); 28 floats per overlay quad.
    pub fn quads(&mut self, recs: &[f32], time: f64, inp: FrameInputs) -> Vec<f32> {
        let a: Vec<f64> = recs.iter().map(|&v| v as f64).collect();
        let n = a.len() / REC;
        let time_scale = a.last().copied().unwrap_or(1.0);
        let floor_above = inp.floor_type != 0;
        let look = self.look.clone();
        let (config, master) = match &look {
            Look::Hsv(c) => (Some(c), None),
            Look::Master(c) => (None, Some(c)),
            Look::Game => (None, None),
        };
        let mut out = Vec::new();
        for k in 0..n {
            self.game_or_hsv(&mut out, &decode(&a, k), time, time_scale, config, master, floor_above, inp);
        }
        out.into_iter().map(|v| v as f32).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn game_or_hsv(&mut self, out: &mut Vec<f64>, r: &Rec, time: f64, time_scale: f64, config: Option<&Config>, master: Option<&Config>, floor_above: bool, inp: FrameInputs) {
        if time < r.spawn {
            return;
        }
        let ts = if time_scale == 0.0 || time_scale.is_nan() { 1.0 } else { time_scale };
        let elapsed = (time - r.anim_start).max(0.0) / ts;
        if r.kind == "good" {
            if elapsed >= SCORE_DURATION {
                return;
            }
            self.flying_score(out, r, elapsed / SCORE_DURATION, config, master, floor_above, inp);
            return;
        }
        if elapsed >= SPRITE_DURATION {
            return;
        }
        if (r.kind == "bad" || r.kind == "bomb") && r.late {
            return;
        }
        if master.is_some() && r.kind == "bomb" {
            return;
        }
        let t = elapsed / SPRITE_DURATION;
        // A text (master's MISS / X, HSV's display), else the game's sprite.
        let display: Option<(String, [f64; 4])> = if master.is_some() {
            Some((if r.kind == "miss" { "MISS" } else { "X" }.into(), [1.0, 0.0, 0.0, 1.0]))
        } else {
            config.and_then(|c| hsv::pick_display(c, r.kind, r.saber_type_ok, r.ordinal, hash01(r.event, 7))).map(|d| (d.text.clone().unwrap_or_default(), d.color))
        };
        let start = r.position;
        let local = rot(inv(r.rotation), start);
        let target = rot(r.rotation, [if local[0] < 0.0 { -1.0 } else { 1.0 } * SPRITE_X_SPREAD, SPRITE_Y, SPRITE_Z]);
        let p = lerp3(start, target, curve(&SPRITE_MOVE, t));
        let fade = curve(&SPRITE_FADE, t);
        if let Some((text, color)) = display {
            let q = self.text(&text, &hsv_text());
            self.emit_tmp(out, &q, p, r.rotation, [color[0], color[1], color[2]], fade);
            return;
        }
        let s = self.sprites[if r.kind == "miss" { 0 } else { 1 }];
        let [w, h] = s.size;
        quad(out, p, r.rotation, [-w / 2.0, h / 2.0], [w / 2.0, h / 2.0], [-w / 2.0, -h / 2.0], 4.0, 1.0, sprite_uv(&s), [1.0, 1.0, 1.0, fade], [0.0; 4]);
    }

    /// FlyingScoreEffect, with HSV's FlyingScoreEffectPatch for a config.
    #[allow(clippy::too_many_arguments)]
    fn flying_score(&mut self, out: &mut Vec<f64>, r: &Rec, t: f64, config: Option<&Config>, master: Option<&Config>, floor_above: bool, inp: FrameInputs) {
        let d = r.definition;
        let max = d[0] + d[2] + d[4] + d[5];
        let mut start = r.position;
        let local = rot(inv(r.rotation), start);
        let ty = if floor_above { 0.25 - 0.1 } else { -0.24 };
        let mut target = rot(r.rotation, [local[0], ty, 7.55]);
        let details = |after: f64, total: f64| Details { gameplay: r.gameplay, before: r.before, center: r.center, after, total, max, cut_normal: r.cut_normal, note_position: r.note_position, cut_point: r.cut_point };
        let cut_score = |after: f64| r.before + r.center + after + d[5];
        let mut alpha_mul = 1.0;
        let mut line = false;
        let (text, rgb): (String, [f64; 3]) = if let Some(c) = config {
            let (text, color) = if r.finished_spawn || (!r.finished && !c.do_intermediate_updates) {
                let after = if c.assume_max_post_swing { d[4] } else { r.after_spawn };
                hsv::judge(c, &details(after, cut_score(r.after_spawn)))
            } else {
                hsv::judge(c, &details(r.after, cut_score(r.after)))
            };
            if let Some(f) = c.fixed_position {
                start = f;
                target = f;
            } else if let Some(o) = c.target_position_offset {
                target = [target[0] + o[0], target[1] + o[1], target[2] + o[2]];
            }
            (text, [color[0], color[1], color[2]])
        } else if let Some(m) = master {
            let score = cut_score(r.after_final);
            let mut rel = (score / max) * 115.0;
            if let Some(ctx) = inp.context {
                if (ctx as i64 & 16) == 16 {
                    rel = 115.0 - rel;
                }
            }
            let j = m.judgments.iter().flatten().find(|x| x.threshold <= rel);
            (bsr_shell_core::json::js_number(score), j.map_or([1.0; 3], |j| [j.color[0], j.color[1], j.color[2]]))
        } else {
            let score = cut_score(r.after);
            alpha_mul = if score > max * 0.9 { 1.0 } else { 0.3 };
            line = r.center == d[0];
            (bsr_shell_core::json::js_number(score), SCORE_COLOR)
        };
        let p = lerp3(start, target, curve(&SCORE_MOVE, t));
        let fade = curve(&SCORE_FADE, t) * alpha_mul;
        if fade <= 0.0 {
            return;
        }
        let opts = if config.is_some() { TextOpts { rich_text: true, style: if inp.italics_off { 0 } else { 2 }, ..score_text() } } else { score_text() };
        let q = self.text(&text, &opts);
        self.emit_tmp(out, &q, p, r.rotation, rgb, fade);
        if line {
            let s = self.sprites[2];
            let [w, h] = s.size;
            quad(out, p, r.rotation, [-w / 2.0, -0.15 + h / 2.0], [w / 2.0, -0.15 + h / 2.0], [-w / 2.0, -0.15 - h / 2.0], 4.0, 1.0, sprite_uv(&s), [rgb[0], rgb[1], rgb[2], fade], [0.0; 4]);
        }
    }

    fn text(&mut self, text: &str, opts: &TextOpts) -> Vec<TmpQuad> {
        let key = format!("{}|{}|{}|{text}", opts.font_size, opts.style, opts.rich_text);
        if let Some(q) = self.cache.get(&key) {
            return q.clone();
        }
        if self.cache.len() > 400 {
            self.cache.clear();
        }
        let q = text_quads(text, &self.font, opts);
        self.cache.insert(key, q.clone());
        q
    }

    /// Vertex colours are Color32; alpha = min(the fade's, the tag's).
    fn emit_tmp(&self, out: &mut Vec<f64>, quads: &[TmpQuad], p: [f64; 3], q: [f64; 4], rgb: [f64; 3], fade: f64) {
        let font = &self.font;
        let byte = |v: f64| (v.max(0.0).min(1.0) * 255.0 + 0.5).floor();
        let base = [byte(rgb[0]), byte(rgb[1]), byte(rgb[2])];
        let fa = byte(fade);
        for g in quads {
            let c = g.color.unwrap_or(base);
            let a = fa.min(g.alpha.unwrap_or(255.0));
            if a <= 0.0 {
                continue;
            }
            let color = [c[0] / 255.0, c[1] / 255.0, c[2] / 255.0, a / 255.0];
            let [tl, bl, tr, _] = g.pts;
            if g.solid {
                quad(out, p, q, tl, tr, bl, 1.0, 1.0, [0.0; 4], color, [0.0; 4]);
                continue;
            }
            let (aw, ah) = (ATLAS_W as f64, ATLAS_H as f64);
            let uv = [(g.uv[0] + font.atlas_x) / aw, (g.uv[1] + font.atlas_y) / ah, (g.uv[2] + font.atlas_x) / aw, (g.uv[3] + font.atlas_y) / ah];
            quad(out, p, q, tl, tr, bl, 0.0, 1.0, uv, color, [if g.bold { font.weight_bold } else { font.weight_normal }, 1.0, font.gradient_scale, font.softness]);
        }
    }
}

fn sprite_uv(s: &Sprite) -> [f64; 4] {
    let (aw, ah) = (ATLAS_W as f64, ATLAS_H as f64);
    [s.x / aw, s.y / ah, (s.x + s.w) / aw, (s.y + s.h) / ah]
}

/// One overlay quad (28 floats): plane points tl / tr / bl placed at p, rotated by q.
#[allow(clippy::too_many_arguments)]
fn quad(out: &mut Vec<f64>, p: [f64; 3], q: [f64; 4], tl: [f64; 2], tr: [f64; 2], bl: [f64; 2], kind: f64, opacity: f64, uv: [f64; 4], color: [f64; 4], params: [f64; 4]) {
    let w = |v: [f64; 2]| {
        let r = rot(q, [v[0], v[1], 0.0]);
        [p[0] + r[0], p[1] + r[1], p[2] + r[2]]
    };
    let (o, a, b) = (w(tl), w(tr), w(bl));
    out.extend_from_slice(&[o[0], o[1], o[2], kind, a[0] - o[0], a[1] - o[1], a[2] - o[2], opacity, b[0] - o[0], b[1] - o[1], b[2] - o[2], 0.0]);
    out.extend_from_slice(&uv);
    out.extend_from_slice(&color);
    out.extend_from_slice(&[0.0; 4]);
    out.extend_from_slice(&params);
}
