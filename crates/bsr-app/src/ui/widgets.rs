//! The page's controls (web/ui.css) drawn with egui's painter: buttons, sliders, switches, segmented groups, rows.

use egui::{
    pos2, vec2, Color32, CornerRadius, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
};

use super::icons::Icons;
use super::style::{self, font, rgba, Weight};

/// --ui-rects: each named control drawn in the frame, its rect in points and its state (a switch's on / off), so a
/// script can click the real controls with real input.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe(pub Vec<(String, [f32; 4], Option<bool>)>);

pub(super) static PROBING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn probe_id() -> Id {
    Id::unique("bsr-ui-rects")
}

/// A named rect of this frame (a no-op unless --ui-rects records).
pub fn probe(ui: &Ui, name: impl FnOnce() -> String, rect: Rect, state: Option<bool>) {
    if !PROBING.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let entry = (
        name(),
        [rect.left(), rect.top(), rect.right(), rect.bottom()],
        state,
    );
    ui.ctx()
        .data_mut(|d| d.get_temp_mut_or_default::<Probe>(probe_id()).0.push(entry));
}

/// The frame's layout faults as probe entries: a text its clip rect cuts at a side ("clipped:<n>:<text>"; top / bottom
/// cuts are scrolls) and a text a later opaque fill covers for a quarter of its visible area or more
/// ("covered:<n>:<text>"; an open popup counts too). Texts scrolled out of their clip are not checked.
pub(super) fn layout_faults(
    shapes: &[egui::epaint::ClippedShape],
) -> Vec<(String, [f32; 4], Option<bool>)> {
    use egui::epaint::Shape;
    fn flatten<'a>(s: &'a Shape, clip: Rect, out: &mut Vec<(Rect, &'a Shape)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| flatten(s, clip, out)),
            s => out.push((clip, s)),
        }
    }
    let mut flat = Vec::new();
    for c in shapes {
        flatten(&c.shape, c.clip_rect, &mut flat);
    }
    let name = |kind: &str, n: usize, t: &egui::epaint::TextShape| {
        let s: String = t
            .galley
            .text()
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect();
        format!("{kind}:{n}:{s}")
    };
    let mut out = Vec::new();
    let (mut clipped, mut covered) = (0, 0);
    for (i, (clip, s)) in flat.iter().enumerate() {
        let Shape::Text(t) = s else { continue };
        if t.galley.text().trim().is_empty() {
            continue;
        }
        let r = t.visual_bounding_rect();
        if !r.is_positive() || !r.intersects(*clip) {
            continue;
        }
        if r.right() > clip.right() + 1.0 || r.left() < clip.left() - 1.0 {
            out.push((
                name("clipped", clipped, t),
                [r.left(), r.top(), r.right(), r.bottom()],
                None,
            ));
            clipped += 1;
        }
        let area = r.intersect(*clip).area();
        let over = flat[i + 1..].iter().any(|(c2, s2)| match s2 {
            Shape::Rect(f) if f.fill.a() == 255 => {
                let x = f.rect.intersect(r).intersect(*clip).intersect(*c2);
                x.is_positive() && x.area() >= 0.25 * area
            }
            _ => false,
        });
        if over {
            out.push((
                name("covered", covered, t),
                [r.left(), r.top(), r.right(), r.bottom()],
                None,
            ));
            covered += 1;
        }
    }
    out
}

/// The UI's motion: 0 full, 1 soft (short fades: the system's reduced motion), 2 none (every state at once).
pub(super) static MOTION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// An animation's 0..1 for `on` over `secs`, as the UI's motion allows (soft: ui.css --soft, 150 ms).
pub fn anim(ctx: &egui::Context, id: Id, on: bool, secs: f32) -> f32 {
    let secs = match MOTION.load(std::sync::atomic::Ordering::Relaxed) {
        0 => secs,
        1 => secs.min(0.15),
        _ => 0.0,
    };
    ctx.animate_bool_with_time(id, on, secs)
}

/// ui.css --ease (cubic-bezier(0.2, 0.8, 0.2, 1)) for t in 0..1.
pub fn ease(t: f32) -> f32 {
    // Newton on x(s) = t, then y(s).
    let (x1, y1, x2, y2) = (0.2f32, 0.8f32, 0.2f32, 1.0f32);
    let bez = |s: f32, a: f32, b: f32| {
        3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s
    };
    let mut s = t.clamp(0.0, 1.0);
    for _ in 0..8 {
        let x = bez(s, x1, x2) - t;
        let dx =
            3.0 * x1 * (1.0 - s) * (1.0 - 3.0 * s) + 3.0 * x2 * s * (2.0 - 3.0 * s) + 3.0 * s * s;
        if dx.abs() < 1e-5 {
            break;
        }
        s = (s - x / dx).clamp(0.0, 1.0);
    }
    bez(s, y1, y2)
}

/// A panel's glass: the fill, the 1 px border, the shadow (--panel-*: 0 12px 40px rgba(0,0,0,0.45)).
pub fn glass(ui: &Ui, rect: Rect, radius: f32, fill: Color32) {
    let shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 40,
        spread: 0,
        color: rgba(0, 0, 0, 0.45),
    };
    ui.painter()
        .add(shadow.as_shape(rect, CornerRadius::same(radius as u8)));
    // The backdrop's blur under the fill.
    super::glass::add(ui, rect, radius, fill);
    ui.painter().rect_filled(rect, radius, fill);
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
}

/// A round-capped line (the page's capsules and round strokes).
pub fn capsule(ui: &Ui, a: Pos2, b: Pos2, width: f32, color: Color32) {
    ui.painter().line_segment([a, b], Stroke::new(width, color));
    ui.painter().circle_filled(a, width / 2.0, color);
    ui.painter().circle_filled(b, width / 2.0, color);
}

/// .barButton: 40 x 40, radius 10, the icon at 20 px; hover rgba(255,255,255,0.1), active (an open popover) accent 0.35.
pub fn bar_button(
    ui: &Ui,
    icons: &mut Icons,
    rect: Rect,
    id: Id,
    icon: &str,
    active: bool,
) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    let bg = if active {
        rgba(232, 49, 125, 0.35)
    } else if r.hovered() {
        style::HOVER
    } else {
        Color32::TRANSPARENT
    };
    // :active scale 0.92
    let rect = if r.is_pointer_button_down_on() {
        rect.shrink(rect.width() * 0.04)
    } else {
        rect
    };
    ui.painter().rect_filled(rect, style::RADIUS_S, bg);
    icons.paint(
        ui,
        icon,
        Rect::from_center_size(rect.center(), vec2(20.0, 20.0)),
        if active { Color32::WHITE } else { style::TEXT },
    );
    r
}

/// .playButton: 44 px round; three 3 x 20 capsules morph between the pause bars and the play triangle (320 ms --ease).
pub fn play_button(ui: &Ui, rect: Rect, id: Id, playing: bool) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    let bg = if r.hovered() {
        rgba(255, 255, 255, 0.18)
    } else {
        rgba(255, 255, 255, 0.1)
    };
    ui.painter()
        .circle_filled(rect.center(), rect.width() / 2.0, bg);
    // t = 1: the pause bars, 0: the play triangle.
    let t = ease(anim(ui.ctx(), id.with("morph"), playing, 0.32));
    // [translate x, y, rotate deg] per bar.
    let play = [[3.361, -4.25, -60.0], [3.361, 4.25, 60.0], [-4.0, 0.0, 0.0]];
    let pause = [[-4.0, 0.0, 0.0], [5.0, 0.0, 0.0], [-4.0, 0.0, 0.0]];
    let c = rect.center() + vec2(-0.5, 0.0);
    for i in 0..3 {
        let l = |k: usize| play[i][k] + (pause[i][k] - play[i][k]) * t;
        let (dx, dy, deg) = (l(0) as f32, l(1) as f32, (l(2) as f32).to_radians());
        let centre = c + vec2(dx, dy);
        // The cap centres are 17 px apart along the rotated vertical axis.
        let half = vec2(-deg.sin(), deg.cos()) * 8.5;
        capsule(ui, centre - half, centre + half, 3.0, Color32::WHITE);
    }
    r
}

/// input[type=range].settingRange: a 4 px track filled with the accent up to the value, a 16 px white thumb (x1.12 on
/// hover). Returns the new value while dragged / clicked (snapped to `step`).
pub fn range(
    ui: &Ui,
    rect: Rect,
    id: Id,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
) -> Option<f64> {
    let r = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
    let keys = super::focus::item(
        ui,
        r.id,
        rect,
        12.0,
        r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()),
    );
    let key_value = keys.range(value, min, max, step);
    let (x0, x1) = (rect.left() + 8.0, rect.right() - 8.0);
    let f = if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let y = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), y - 2.0), pos2(rect.right(), y + 2.0));
    ui.painter()
        .rect_filled(track, 4.0, rgba(255, 255, 255, 0.16));
    let fill_to = x0 + (x1 - x0) * f;
    ui.painter().rect_filled(
        Rect::from_min_max(
            track.min,
            pos2(fill_to.max(track.left() + 4.0), track.bottom()),
        ),
        4.0,
        style::ACCENT,
    );
    let knob = pos2(fill_to, y);
    // A 22 px thumb under pointer: coarse.
    let base = if cfg!(target_os = "ios") { 11.0 } else { 8.0 };
    let radius = if r.hovered() || r.dragged() {
        base * 1.12
    } else {
        base
    };
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), radius + 1.0, rgba(0, 0, 0, 0.35));
    ui.painter().circle_filled(knob, radius, Color32::WHITE);
    if r.dragged() || r.clicked() || r.is_pointer_button_down_on() {
        if let Some(p) = r.interact_pointer_pos() {
            let f = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f64;
            let raw = min + f * (max - min);
            let v = if step > 0.0 {
                min + ((raw - min) / step).round() * step
            } else {
                raw
            };
            let v = round_to_step(v.clamp(min, max), step);
            if (v - value).abs() > 1e-12 {
                return Some(v);
            }
        }
    }
    key_value
}

/// A colour input (egui's colour button and its picker) filling `rect`, in the panel's keyboard focus: Enter / Space
/// open its picker. Whether the colour changed.
pub fn colour_input(ui: &mut Ui, rect: Rect, rgb: &mut [u8; 3]) -> bool {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        colour_button_keyed(ui, rgb)
    })
    .inner
}

/// colour_input's button in the current Ui (its scope made by the caller).
pub fn colour_button_keyed(ui: &mut Ui, rgb: &mut [u8; 3]) -> bool {
    // The id egui's colour button gives its popup: the next auto id's, taken before the button allocates it.
    let popup = ui.auto_id_with("popup");
    // Before the button: a popup egui does not show in the pass it was opened in is closed at the pass's end.
    if super::focus::activated(popup.with("focus")) {
        egui::Popup::toggle_id(ui.ctx(), popup);
    }
    let r = egui::widgets::color_picker::color_edit_button_srgb(ui, rgb);
    let _ = super::focus::item(ui, popup.with("focus"), r.rect, 4.0, r.clicked());
    if super::focus::focused() == Some(popup.with("focus")) {
        probe(
            ui,
            || "colour:focus".into(),
            r.rect,
            Some(egui::Popup::is_id_open(ui.ctx(), popup)),
        );
    }
    r.changed()
}

/// A stepped value as a range input's value string reads it (the step's decimals; no float noise).
pub fn round_to_step(v: f64, step: f64) -> f64 {
    let decimals = format!("{step}").split('.').nth(1).map_or(0, str::len) as i32;
    let k = 10f64.powi(decimals);
    (v * k).round() / k
}

/// .switch: 38 x 22; off rgba(255,255,255,0.16), on the --grad (#8e54e9 -> #e8317d); the 16 px knob slides 16 px.
pub fn switch(ui: &Ui, rect: Rect, id: Id, on: bool) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    let t = ease(anim(ui.ctx(), id.with("knob"), on, 0.18));
    let rect = Rect::from_center_size(rect.center(), vec2(38.0, 22.0));
    // The off fill fades as the gradient comes, leaving no light rim under the gradient's soft edge.
    if t < 1.0 {
        ui.painter()
            .rect_filled(rect, 11.0, rgba(255, 255, 255, 0.16 * (1.0 - t)));
    }
    if t > 0.0 {
        // The gradient pill: a fan of the rounded outline coloured by x, with a one-pixel soft edge (a hard edge
        // stair-steps at 1x).
        let feather = 1.0 / ui.ctx().pixels_per_point();
        let mut mesh = egui::Mesh::default();
        let n = 24;
        let c = rect.center();
        mesh.colored_vertex(c, grad_at(0.5, t));
        // Each outline point: its cap's centre and the outward unit normal.
        let mut outline = Vec::new();
        for (cx, from) in [(rect.left() + 11.0, 0.5), (rect.right() - 11.0, 1.5)] {
            for i in 0..=n {
                let a = std::f32::consts::PI * (from + i as f32 / n as f32);
                outline.push((pos2(cx, c.y), vec2(a.cos(), a.sin())));
            }
        }
        for (centre, normal) in &outline {
            let p = *centre + *normal * (11.0 - feather / 2.0);
            mesh.colored_vertex(p, grad_at((p.x - rect.left()) / rect.width(), t));
        }
        for (centre, normal) in &outline {
            mesh.colored_vertex(
                *centre + *normal * (11.0 + feather / 2.0),
                Color32::TRANSPARENT,
            );
        }
        let m = outline.len() as u32;
        for i in 0..m {
            let j = (i + 1) % m;
            mesh.add_triangle(0, 1 + i, 1 + j);
            // The soft ring: inner i, j to outer i, j.
            mesh.add_triangle(1 + i, 1 + m + i, 1 + j);
            mesh.add_triangle(1 + j, 1 + m + i, 1 + m + j);
        }
        ui.painter().add(mesh);
    }
    let knob = pos2(rect.left() + 3.0 + 8.0 + 16.0 * t, rect.center().y);
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), 9.0, rgba(0, 0, 0, 0.3));
    ui.painter().circle_filled(knob, 8.0, Color32::WHITE);
    r
}

fn grad_at(x: f32, alpha: f32) -> Color32 {
    let a = style::ACCENT2;
    let b = style::ACCENT;
    let l = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * x.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b())).gamma_multiply(alpha)
}

/// .segmented: a 3 px padded group (radius 11, rgba(255,255,255,0.07)); its buttons radius 8, 600 weight, dim; the chosen
/// one white on rgba(255,255,255,0.14), or on the accent (`accent`: the start tabs, the volume mode). Returns the clicked
/// index.
pub fn segmented(
    ui: &Ui,
    pos: Pos2,
    id: Id,
    labels: &[&str],
    chosen: usize,
    accent: bool,
    size: f32,
) -> (Rect, Option<usize>) {
    segmented_wrap(ui, pos, id, labels, chosen, accent, size, f32::INFINITY)
}

/// `segmented` within `max_w`: the segments wrap onto more rows when they don't fit.
#[allow(clippy::too_many_arguments)]
pub fn segmented_wrap(
    ui: &Ui,
    pos: Pos2,
    id: Id,
    labels: &[&str],
    chosen: usize,
    accent: bool,
    size: f32,
    max_w: f32,
) -> (Rect, Option<usize>) {
    let f = font(size, Weight::Semibold);
    let pad = if size < 13.0 {
        vec2(12.0, 4.0)
    } else {
        vec2(12.0, 6.0)
    };
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap(l.to_string(), f.clone(), style::TEXT)
                .size()
                .x
                + 2.0 * pad.x
        })
        .collect();
    let h = size * 1.4 + 2.0 * pad.y;
    // Rows filled up to max_w (the group's 3 px inset on both sides).
    let mut places = Vec::with_capacity(widths.len());
    let (mut x, mut row, mut widest) = (0.0f32, 0usize, 0.0f32);
    for w in &widths {
        if x > 0.0 && x + w + 6.0 > max_w {
            row += 1;
            x = 0.0;
        }
        places.push(pos2(pos.x + 3.0 + x, pos.y + 3.0 + row as f32 * h));
        x += w;
        widest = widest.max(x);
    }
    let total = Rect::from_min_size(pos, vec2(widest + 6.0, (row + 1) as f32 * h + 6.0));
    ui.painter()
        .rect_filled(total, 11.0, rgba(255, 255, 255, 0.07));
    let mut clicked = None;
    for (i, (l, w)) in labels.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(places[i], vec2(*w, h));
        let resp = ui.interact(r, id.with(i), Sense::CLICK);
        let on = i == chosen;
        let (bg, fg) = if on {
            (
                if accent {
                    if resp.hovered() {
                        style::ACCENT_HOVER
                    } else {
                        style::ACCENT
                    }
                } else {
                    rgba(255, 255, 255, 0.14)
                },
                Color32::WHITE,
            )
        } else if resp.hovered() {
            (rgba(255, 255, 255, 0.08), style::TEXT)
        } else {
            (Color32::TRANSPARENT, style::DIM)
        };
        ui.painter().rect_filled(r, 8.0, bg);
        ui.painter()
            .text(r.center(), egui::Align2::CENTER_CENTER, l, f.clone(), fg);
        probe(ui, || format!("seg:{l}"), r, Some(on));
        let keys = super::focus::item(ui, resp.id, r, 8.0, resp.clicked());
        if resp.clicked() || keys.activate() {
            clicked = Some(i);
        }
    }
    (total, clicked)
}

/// A button registered with focus::item clicked, or activated by Enter / Space while it has the keyboard focus.
pub fn activated(r: &Response) -> bool {
    r.clicked() || super::focus::activated(r.id)
}

fn pill_fill(r: &Response, on: bool) -> Color32 {
    if on {
        if r.hovered() {
            style::ACCENT_HOVER
        } else {
            style::ACCENT
        }
    } else if r.hovered() {
        rgba(255, 255, 255, 0.16)
    } else {
        rgba(255, 255, 255, 0.08)
    }
}

/// .settingButton / .presetRow buttons (a button of the keyboard focus: [`activated`] reads it).
pub fn pill(ui: &Ui, rect: Rect, id: Id, label: &str, on: bool, size: f32) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    let _ = super::focus::item(ui, r.id, rect, rect.height() / 2.0, r.clicked());
    ui.painter()
        .rect_filled(rect, rect.height() / 2.0, pill_fill(&r, on));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font(
            size,
            if on {
                Weight::Semibold
            } else {
                Weight::Regular
            },
        ),
        if on { Color32::WHITE } else { style::TEXT },
    );
    r
}

/// .presetRow button.modifier: a pill whose label is bold either way.
pub fn pill_bold(ui: &Ui, rect: Rect, id: Id, label: &str, on: bool, size: f32) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    ui.painter()
        .rect_filled(rect, rect.height() / 2.0, pill_fill(&r, on));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font(size, Weight::Bold),
        if on { Color32::WHITE } else { style::TEXT },
    );
    r
}

pub fn text_width(ui: &Ui, text: &str, f: &egui::FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), f.clone(), style::TEXT)
        .size()
        .x
}

/// A text cut to `max` px with an ellipsis (text-overflow: ellipsis).
pub fn ellipsize(ui: &Ui, text: &str, f: &egui::FontId, max: f32) -> String {
    if text_width(ui, text, f) <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + "\u{2026}";
        if text_width(ui, &s, f) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "\u{2026}"
}

/// A settings row's box with its label; returns the label's rect.
pub fn row(ui: &Ui, rect: Rect, label: &str) -> Rect {
    if ui.rect_contains_pointer(rect) {
        ui.painter()
            .rect_filled(rect, 10.0, rgba(255, 255, 255, 0.04));
    }
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font(13.0, Weight::Regular),
        style::TEXT,
    )
}

/// A range row's box and label. In a narrow pane the label and the range (190 px, at least 90) shrink in proportion to
/// their widths, as flex-shrink does, and the label wraps. Returns the label's rect and the range's width.
pub fn range_row(ui: &Ui, rect: Rect, label: &str) -> (Rect, f32) {
    let room = rect.width() - 10.0 - 12.0 - 12.0 - 42.0 - 10.0;
    let f = font(13.0, Weight::Regular);
    let lw = text_width(ui, label, &f);
    let sw = if lw + 190.0 <= room {
        190.0
    } else {
        (190.0 - (lw + 190.0 - room) * 190.0 / (lw + 190.0)).max(90.0)
    };
    if lw <= room - sw {
        return (row(ui, rect, label), sw);
    }
    if ui.rect_contains_pointer(rect) {
        ui.painter()
            .rect_filled(rect, 10.0, rgba(255, 255, 255, 0.04));
    }
    let galley = ui
        .painter()
        .layout(label.to_owned(), f, style::TEXT, (room - sw).max(40.0));
    let pos = pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
    let r = Rect::from_min_size(pos, galley.size());
    ui.painter().galley(pos, galley, style::TEXT);
    (r, sw)
}

/// .tab-pane h3: an uppercase section title (11 px, 700, faint, letter-spaced).
pub fn section(ui: &Ui, pos: Pos2, title: &str) {
    let spaced: String = title
        .to_uppercase()
        .chars()
        .flat_map(|c| [c, '\u{200a}'])
        .collect();
    ui.painter().text(
        pos,
        egui::Align2::LEFT_TOP,
        spaced.trim_end(),
        font(11.0, Weight::Bold),
        style::FAINT,
    );
}

/// .hint: 11 px faint text wrapped to `width`; returns its height.
pub fn hint(ui: &Ui, pos: Pos2, width: f32, text: &str, color: Color32) -> f32 {
    let galley = ui
        .painter()
        .layout(text.to_owned(), font(11.0, Weight::Regular), color, width);
    let h = galley.size().y;
    ui.painter().galley(pos, galley, color);
    h
}
