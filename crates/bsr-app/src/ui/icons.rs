//! The page's icons: web/icons.js's 24-unit SVG markup (the one source), flattened into polylines and rasterized into
//! alpha masks at the size they show (fills by the nonzero rule, strokes round-capped and round-joined as the page's).
//! egui tints the mask (the page's currentColor). No SVG crate.

use std::collections::HashMap;

const SOURCE: &str = include_str!("../../../../web/icons.js");
/// Samples per pixel along each axis.
const SS: usize = 4;

#[derive(Clone, Debug)]
enum Paint {
    Fill,
    Stroke(f32),
}

/// One SVG element: its flattened subpaths (closed ones repeat their first point) in 24-unit space.
#[derive(Clone, Debug)]
struct Element {
    paint: Paint,
    subpaths: Vec<Vec<[f32; 2]>>,
}

pub struct Icons {
    shapes: HashMap<String, Vec<Element>>,
    /// (name, pixel size) -> the egui texture of its mask.
    textures: HashMap<(String, u32), egui::TextureHandle>,
}

impl Icons {
    pub fn new() -> Icons {
        Icons {
            shapes: parse_icons(SOURCE),
            textures: HashMap::new(),
        }
    }

    /// The icon's mask texture at `px` pixels square (None: icons.js has no such icon).
    pub fn texture(&mut self, ctx: &egui::Context, name: &str, px: u32) -> Option<egui::TextureId> {
        let key = (name.to_owned(), px.max(1));
        if let Some(t) = self.textures.get(&key) {
            return Some(t.id());
        }
        let shape = self.shapes.get(name)?;
        let alpha = rasterize(shape, key.1 as usize);
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [key.1 as usize, key.1 as usize],
            &alpha
                .iter()
                .flat_map(|a| [255, 255, 255, *a])
                .collect::<Vec<u8>>(),
        );
        let t = ctx.load_texture(
            format!("icon {name} {px}"),
            image,
            egui::TextureOptions::LINEAR,
        );
        let id = t.id();
        self.textures.insert(key, t);
        Some(id)
    }

    /// `paint` turned by `angle` radians about the rect's centre.
    pub fn paint_rotated(
        &mut self,
        ui: &egui::Ui,
        name: &str,
        rect: egui::Rect,
        color: egui::Color32,
        angle: f32,
    ) {
        if angle.abs() < 1e-4 {
            return self.paint(ui, name, rect, color);
        }
        let ppp = ui.ctx().pixels_per_point();
        let side = rect.width().min(rect.height());
        let px = (side * ppp).round().max(1.0) as u32;
        let size = px as f32 / ppp;
        if let Some(id) = self.texture(ui.ctx(), name, px) {
            let mut mesh = egui::Mesh::with_texture(id);
            let r = egui::Rect::from_center_size(rect.center(), egui::vec2(size, size));
            mesh.add_rect_with_uv(
                r,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                color,
            );
            mesh.rotate(egui::emath::Rot2::from_angle(angle), rect.center());
            ui.painter().add(egui::Shape::mesh(mesh));
        }
    }

    /// The icon in `rect` (square, centred), tinted `color`.
    pub fn paint(&mut self, ui: &egui::Ui, name: &str, rect: egui::Rect, color: egui::Color32) {
        let ppp = ui.ctx().pixels_per_point();
        let side = rect.width().min(rect.height());
        let px = (side * ppp).round().max(1.0) as u32;
        // On whole pixels: crisp.
        let size = px as f32 / ppp;
        let min = rect.center() - egui::vec2(size, size) / 2.0;
        let min = egui::pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
        if let Some(id) = self.texture(ui.ctx(), name, px) {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(
                id,
                egui::Rect::from_min_size(min, egui::vec2(size, size)),
                uv,
                color,
            );
        }
    }
}

/// icons.js's `PATHS` object: name -> its markup with ${S} / ${F} substituted.
fn parse_icons(src: &str) -> HashMap<String, Vec<Element>> {
    let consts = |name: &str| -> String {
        let start = src
            .find(&format!("const {name} = '"))
            .map(|i| i + name.len() + 10);
        start
            .and_then(|s| src[s..].find('\'').map(|e| src[s..s + e].to_owned()))
            .unwrap_or_default()
    };
    let (stroke, fill) = (consts("S"), consts("F"));
    let mut out = HashMap::new();
    let Some(body_start) = src.find("const PATHS = {") else {
        return out;
    };
    let body = &src[body_start + 15..];
    let body = &body[..body.find("\n};").unwrap_or(body.len())];
    let mut rest = body;
    while let Some(tick) = rest.find('`') {
        // The key before the template: `name:` or `'name':` on the same line.
        let line_start = rest[..tick].rfind('\n').map_or(0, |i| i + 1);
        let key_text = rest[line_start..tick]
            .trim()
            .trim_end_matches(':')
            .trim()
            .trim_matches('\'')
            .to_owned();
        let Some(end) = rest[tick + 1..].find('`') else {
            break;
        };
        let markup = rest[tick + 1..tick + 1 + end]
            .replace("${S}", &stroke)
            .replace("${F}", &fill);
        rest = &rest[tick + end + 2..];
        if key_text.starts_with("//") || key_text.is_empty() {
            continue;
        }
        out.insert(key_text, parse_markup(&markup));
    }
    out
}

fn attr<'a>(el: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = el[from..].find(name) {
        let at = from + i;
        let before = el[..at].chars().last();
        let after = &el[at + name.len()..];
        if before.is_some_and(|c| c.is_whitespace()) && after.starts_with("=\"") {
            let v = &after[2..];
            return v.find('"').map(|e| &v[..e]);
        }
        from = at + name.len();
    }
    None
}

fn num(el: &str, name: &str) -> f32 {
    attr(el, name)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0.0)
}

fn parse_markup(markup: &str) -> Vec<Element> {
    let mut out = Vec::new();
    for part in markup.split('<').skip(1) {
        let tag: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        let el = &part[tag.len()..];
        let paint = if attr(el, "fill").is_some_and(|f| f != "none") {
            Paint::Fill
        } else {
            Paint::Stroke(
                attr(el, "stroke-width")
                    .and_then(|w| w.parse().ok())
                    .unwrap_or(2.0),
            )
        };
        let mut subpaths = match tag.as_str() {
            "path" => attr(el, "d").map(path_subpaths).unwrap_or_default(),
            "circle" => vec![ellipse(
                num(el, "cx"),
                num(el, "cy"),
                num(el, "r"),
                num(el, "r"),
            )],
            "ellipse" => vec![ellipse(
                num(el, "cx"),
                num(el, "cy"),
                num(el, "rx"),
                num(el, "ry"),
            )],
            "rect" => vec![round_rect(
                num(el, "x"),
                num(el, "y"),
                num(el, "width"),
                num(el, "height"),
                num(el, "rx"),
            )],
            "line" => vec![vec![
                [num(el, "x1"), num(el, "y1")],
                [num(el, "x2"), num(el, "y2")],
            ]],
            _ => continue,
        };
        // transform="scale(s)" / "translate(x y)".
        if let Some(t) = attr(el, "transform") {
            let args = |f: &str| -> Vec<f32> {
                t.split(f)
                    .nth(1)
                    .and_then(|r| r.split(')').next())
                    .map(|a| {
                        a.split([',', ' '])
                            .filter_map(|x| x.trim().parse().ok())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let (mut s, mut d) = ([1.0, 1.0], [0.0, 0.0]);
            if t.contains("scale(") {
                let a = args("scale(");
                s = [
                    a.first().copied().unwrap_or(1.0),
                    a.get(1).or(a.first()).copied().unwrap_or(1.0),
                ];
            }
            if t.contains("translate(") {
                let a = args("translate(");
                d = [
                    a.first().copied().unwrap_or(0.0),
                    a.get(1).copied().unwrap_or(0.0),
                ];
            }
            for sp in &mut subpaths {
                for p in sp.iter_mut() {
                    *p = [p[0] * s[0] + d[0], p[1] * s[1] + d[1]];
                }
            }
        }
        out.push(Element { paint, subpaths });
    }
    out
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<[f32; 2]> {
    let n = 64;
    (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<[f32; 2]> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut out = Vec::new();
    let corners = [
        (x + w - r, y + r, -0.25),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, 0.25),
        (x + r, y + r, 0.5),
    ];
    for (cx, cy, start) in corners {
        for i in 0..=8 {
            let a = (start + i as f32 / 8.0 * 0.25) * std::f32::consts::TAU;
            out.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
    }
    out.push(out[0]);
    out
}

/// SVG path data.
struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

impl Tokens<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',')
        {
            self.i += 1;
        }
    }
    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            return Some(c);
        }
        None
    }
    fn at_number(&mut self) -> bool {
        self.skip();
        self.s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_digit() || *c == b'-' || *c == b'+' || *c == b'.')
    }
    fn number(&mut self) -> f32 {
        self.skip();
        let start = self.i;
        let mut seen_dot = false;
        let mut seen_e = false;
        if self.i < self.s.len() && (self.s[self.i] == b'-' || self.s[self.i] == b'+') {
            self.i += 1;
        }
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !seen_dot && !seen_e {
                seen_dot = true;
                self.i += 1;
            } else if (c == b'e' || c == b'E') && !seen_e {
                seen_e = true;
                self.i += 1;
                if self.i < self.s.len() && (self.s[self.i] == b'-' || self.s[self.i] == b'+') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0.0)
    }
    /// An arc flag: one character 0 / 1 (flags may be written without separators).
    fn flag(&mut self) -> bool {
        self.skip();
        let c = self.s.get(self.i).copied().unwrap_or(b'0');
        self.i += 1;
        c == b'1'
    }
}

fn path_subpaths(d: &str) -> Vec<Vec<[f32; 2]>> {
    let mut t = Tokens {
        s: d.as_bytes(),
        i: 0,
    };
    let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut cur: Vec<[f32; 2]> = Vec::new();
    let (mut p, mut start) = ([0.0f32, 0.0], [0.0f32, 0.0]);
    let mut last_ctrl: Option<[f32; 2]> = None;
    let mut cmd = b'M';
    loop {
        if let Some(c) = t.command() {
            cmd = c;
            if c == b'Z' || c == b'z' {
                if !cur.is_empty() {
                    cur.push(start);
                    out.push(std::mem::take(&mut cur));
                }
                p = start;
                last_ctrl = None;
                continue;
            }
        } else if !t.at_number() {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { p } else { [0.0, 0.0] };
        let pt = |t: &mut Tokens| {
            let x = t.number();
            let y = t.number();
            [base[0] + x, base[1] + y]
        };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
                p = pt(&mut t);
                start = p;
                cur.push(p);
                // Later pairs are line-tos.
                cmd = if rel { b'l' } else { b'L' };
                last_ctrl = None;
            }
            b'L' => {
                p = pt(&mut t);
                cur.push(p);
                last_ctrl = None;
            }
            b'H' => {
                let x = t.number();
                p = [if rel { p[0] + x } else { x }, p[1]];
                cur.push(p);
                last_ctrl = None;
            }
            b'V' => {
                let y = t.number();
                p = [p[0], if rel { p[1] + y } else { y }];
                cur.push(p);
                last_ctrl = None;
            }
            b'C' | b'S' => {
                let c1 = if cmd.to_ascii_uppercase() == b'C' {
                    pt(&mut t)
                } else {
                    last_ctrl.map_or(p, |c| [2.0 * p[0] - c[0], 2.0 * p[1] - c[1]])
                };
                let c2 = pt(&mut t);
                let e = pt(&mut t);
                for i in 1..=16 {
                    let u = i as f32 / 16.0;
                    let v = 1.0 - u;
                    let w = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
                    cur.push([
                        w[0] * p[0] + w[1] * c1[0] + w[2] * c2[0] + w[3] * e[0],
                        w[0] * p[1] + w[1] * c1[1] + w[2] * c2[1] + w[3] * e[1],
                    ]);
                }
                last_ctrl = Some(c2);
                p = e;
            }
            b'Q' | b'T' => {
                let c = if cmd.to_ascii_uppercase() == b'Q' {
                    pt(&mut t)
                } else {
                    last_ctrl.map_or(p, |c| [2.0 * p[0] - c[0], 2.0 * p[1] - c[1]])
                };
                let e = pt(&mut t);
                for i in 1..=12 {
                    let u = i as f32 / 12.0;
                    let v = 1.0 - u;
                    cur.push([
                        v * v * p[0] + 2.0 * v * u * c[0] + u * u * e[0],
                        v * v * p[1] + 2.0 * v * u * c[1] + u * u * e[1],
                    ]);
                }
                last_ctrl = Some(c);
                p = e;
            }
            b'A' => {
                let (rx, ry, rot) = (t.number(), t.number(), t.number());
                let (large, sweep) = (t.flag(), t.flag());
                let e = pt(&mut t);
                arc(&mut cur, p, e, rx, ry, rot, large, sweep);
                p = e;
                last_ctrl = None;
            }
            _ => break,
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// SVG's endpoint arc (the spec's implementation notes F.6), flattened into `out` (the start point already in).
#[allow(clippy::too_many_arguments)]
fn arc(
    out: &mut Vec<[f32; 2]>,
    p0: [f32; 2],
    p1: [f32; 2],
    rx: f32,
    ry: f32,
    rot_deg: f32,
    large: bool,
    sweep: bool,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || p0 == p1 {
        out.push(p1);
        return;
    }
    let phi = rot_deg.to_radians();
    let (c, s) = (phi.cos(), phi.sin());
    let dx = (p0[0] - p1[0]) / 2.0;
    let dy = (p0[1] - p1[1]) / 2.0;
    let x1 = c * dx + s * dy;
    let y1 = -s * dx + c * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
    if large == sweep {
        k = -k;
    }
    let cx1 = k * rx * y1 / ry;
    let cy1 = -k * ry * x1 / rx;
    let cx = c * cx1 - s * cy1 + (p0[0] + p1[0]) / 2.0;
    let cy = s * cx1 + c * cy1 + (p0[1] + p1[1]) / 2.0;
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = angle(
        (x1 - cx1) / rx,
        (y1 - cy1) / ry,
        (-x1 - cx1) / rx,
        (-y1 - cy1) / ry,
    );
    if !sweep && dt > 0.0 {
        dt -= std::f32::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f32::consts::TAU;
    }
    let n = ((dt.abs() / std::f32::consts::TAU) * 64.0).ceil().max(4.0) as usize;
    for i in 1..=n {
        let a = t1 + dt * i as f32 / n as f32;
        let (x, y) = (rx * a.cos(), ry * a.sin());
        out.push([c * x - s * y + cx, s * x + c * y + cy]);
    }
}

fn seg_dist2(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 {
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (apx - t * abx, apy - t * aby);
    dx * dx + dy * dy
}

/// The nonzero winding number of `p` around the element's subpaths (each closed for the fill, as SVG fills).
fn winding(p: [f32; 2], subpaths: &[Vec<[f32; 2]>]) -> i32 {
    let mut w = 0;
    for sp in subpaths {
        let n = sp.len();
        for i in 0..n {
            let a = sp[i];
            let b = sp[(i + 1) % n];
            if a[1] <= p[1] {
                if b[1] > p[1]
                    && (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]) > 0.0
                {
                    w += 1;
                }
            } else if b[1] <= p[1]
                && (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]) < 0.0
            {
                w -= 1;
            }
        }
    }
    w
}

/// The icon's coverage, `px` x `px` (row-major, 0..255).
fn rasterize(elements: &[Element], px: usize) -> Vec<u8> {
    let scale = 24.0 / px as f32;
    let mut out = vec![0u8; px * px];
    for y in 0..px {
        for x in 0..px {
            let mut covered = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let p = [
                        (x as f32 + (sx as f32 + 0.5) / SS as f32) * scale,
                        (y as f32 + (sy as f32 + 0.5) / SS as f32) * scale,
                    ];
                    let hit = elements.iter().any(|e| match e.paint {
                        Paint::Fill => winding(p, &e.subpaths) != 0,
                        Paint::Stroke(w) => {
                            let r2 = (w / 2.0) * (w / 2.0);
                            e.subpaths.iter().any(|sp| {
                                sp.windows(2).any(|s| seg_dist2(p, s[0], s[1]) <= r2)
                                    || (sp.len() == 1 && seg_dist2(p, sp[0], sp[0]) <= r2)
                            })
                        }
                    });
                    covered += hit as usize;
                }
            }
            out[y * px + x] = ((covered * 255 + SS * SS / 2) / (SS * SS)) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_icons_js() {
        let icons = parse_icons(SOURCE);
        for name in [
            "gear",
            "volume-up",
            "volume-down",
            "volume-mute",
            "expand",
            "compress",
            "vr-cardboard",
            "folder-open",
            "cube",
            "xmark",
            "map",
            "video",
            "display",
            "circle-play",
        ] {
            let e = icons.get(name).unwrap_or_else(|| panic!("no icon {name}"));
            assert!(
                !e.is_empty() && e.iter().all(|e| !e.subpaths.is_empty()),
                "{name}: {e:?}"
            );
        }
        // The play triangle: filled, three corners and the close.
        let play = &icons["play"][0];
        assert!(matches!(play.paint, Paint::Fill));
        assert_eq!(
            play.subpaths[0],
            vec![[7.0, 4.0], [20.0, 12.0], [7.0, 20.0], [7.0, 4.0]]
        );
        // A circle of radius 9 (stroke 2) covers its ring, not its centre.
        let mask = rasterize(&icons["clock"], 24);
        assert_eq!(mask[12 * 24 + 3], 255, "the ring at x 3");
        assert!(mask[6 * 24 + 12] < 255);
    }

    #[test]
    fn arcs_close() {
        // A full circle drawn as two half arcs ends where it started.
        let sp = path_subpaths("M12 15.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7z");
        let first = sp[0][0];
        let mid = sp[0][sp[0].len() / 2];
        assert!(
            (first[1] - 15.5).abs() < 1e-4 && (mid[1] - 8.5).abs() < 0.2,
            "{first:?} {mid:?}"
        );
    }
}
