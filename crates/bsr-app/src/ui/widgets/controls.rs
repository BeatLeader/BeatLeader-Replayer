use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui,
};

use super::motion::{anim, ease};
use super::probe::probe;
use crate::ui::focus;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};

const RANGE_THUMB_RADIUS: f32 = if crate::platform::TRAITS.touch_screen {
    11.0
} else {
    8.0
};
const SWITCH_SIZE: egui::Vec2 = egui::Vec2::new(38.0, 22.0);

pub(in crate::ui) fn glass(ui: &Ui, rect: Rect, radius: f32, fill: Color32) {
    let shadow = egui::epaint::Shadow {
        offset: [0, 12],
        blur: 40,
        spread: 0,
        color: rgba(0, 0, 0, 0.45),
    };
    ui.painter()
        .add(shadow.as_shape(rect, CornerRadius::same(radius as u8)));
    crate::ui::glass::add(ui, rect, radius, fill);
    ui.painter().rect_filled(rect, radius, fill);
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
}

fn capsule(ui: &Ui, a: Pos2, b: Pos2, width: f32, color: Color32) {
    ui.painter().line_segment([a, b], Stroke::new(width, color));
    ui.painter().circle_filled(a, width / 2.0, color);
    ui.painter().circle_filled(b, width / 2.0, color);
}

pub(in crate::ui) fn bar_button(
    ui: &Ui,
    icons: &mut Icons,
    rect: Rect,
    id: Id,
    icon: Icon,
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

pub(in crate::ui) fn play_button(ui: &Ui, rect: Rect, id: Id, playing: bool) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    let bg = if r.hovered() {
        rgba(255, 255, 255, 0.18)
    } else {
        rgba(255, 255, 255, 0.1)
    };
    ui.painter()
        .circle_filled(rect.center(), rect.width() / 2.0, bg);
    let to_pause = ease(anim(ui.ctx(), id.with("morph"), playing, 0.32));
    let play = [[3.361, -4.25, -60.0], [3.361, 4.25, 60.0], [-4.0, 0.0, 0.0]];
    let pause = [[-4.0, 0.0, 0.0], [5.0, 0.0, 0.0], [-4.0, 0.0, 0.0]];
    let c = rect.center() + vec2(-0.5, 0.0);
    for i in 0..3 {
        let l = |k: usize| play[i][k] + (pause[i][k] - play[i][k]) * to_pause;
        let (dx, dy, deg) = (l(0), l(1), l(2).to_radians());
        let centre = c + vec2(dx, dy);
        let half_length = vec2(-deg.sin(), deg.cos()) * 8.5;
        capsule(
            ui,
            centre - half_length,
            centre + half_length,
            3.0,
            Color32::WHITE,
        );
    }
    r
}

pub(in crate::ui) fn range(
    ui: &Ui,
    rect: Rect,
    id: Id,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
) -> Option<f64> {
    let r = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
    let keys = focus::item(
        ui,
        r.id,
        rect,
        12.0,
        r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()),
    );
    let key_value = keys.range(value, min, max, step);
    let (x0, x1) = (rect.left() + 8.0, rect.right() - 8.0);
    let fraction = if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let y = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), y - 2.0), pos2(rect.right(), y + 2.0));
    ui.painter()
        .rect_filled(track, 4.0, rgba(255, 255, 255, 0.16));
    let fill_to = x0 + (x1 - x0) * fraction;
    ui.painter().rect_filled(
        Rect::from_min_max(
            track.min,
            pos2(fill_to.max(track.left() + 4.0), track.bottom()),
        ),
        4.0,
        style::ACCENT,
    );
    let knob = pos2(fill_to, y);
    let radius = if r.hovered() || r.dragged() {
        RANGE_THUMB_RADIUS * 1.12
    } else {
        RANGE_THUMB_RADIUS
    };
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), radius + 1.0, rgba(0, 0, 0, 0.35));
    ui.painter().circle_filled(knob, radius, Color32::WHITE);
    if r.dragged() || r.clicked() || r.is_pointer_button_down_on() {
        if let Some(p) = r.interact_pointer_pos() {
            let fraction = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f64;
            let raw = min + fraction * (max - min);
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

pub(in crate::ui) fn typed_number(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    shown: &str,
    placeholder: &str,
    enabled: bool,
) -> Option<f64> {
    let typing = id.with("typing");
    let mut text = if ui.memory(|m| m.has_focus(id)) {
        ui.data(|d| d.get_temp::<String>(typing))
            .unwrap_or_else(|| shown.to_owned())
    } else {
        shown.to_owned()
    };
    let edit = egui::TextEdit::singleline(&mut text)
        .id(id)
        .font(font(12.0, Weight::Regular))
        .text_color(style::TEXT)
        .hint_text(placeholder)
        .margin(vec2(5.0, 3.0))
        .align(Align2::RIGHT_CENTER)
        .interactive(enabled);
    let r = ui.put(rect, edit);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(typing, text));
        return None;
    }
    if !r.lost_focus() {
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(typing));
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return None;
    }
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

pub(in crate::ui) fn colour_input(ui: &mut Ui, rect: Rect, rgb: &mut [u8; 3]) -> bool {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        colour_button_keyed(ui, rgb)
    })
    .inner
}

pub(in crate::ui) fn colour_button_keyed(ui: &mut Ui, rgb: &mut [u8; 3]) -> bool {
    // The id egui's colour button gives its popup: the next auto id's, taken before the button allocates it.
    let popup = ui.auto_id_with("popup");
    // Toggled before the button: egui closes a popup at the end of a pass that did not show it.
    if focus::activated(popup.with("focus")) {
        egui::Popup::toggle_id(ui.ctx(), popup);
    }
    let r = egui::widgets::color_picker::color_edit_button_srgb(ui, rgb);
    let _ = focus::item(ui, popup.with("focus"), r.rect, 4.0, r.clicked());
    if focus::focused() == Some(popup.with("focus")) {
        probe(
            ui,
            || "colour:focus".into(),
            r.rect,
            Some(egui::Popup::is_id_open(ui.ctx(), popup)),
        );
    }
    r.changed()
}

/// Rounded to the step's decimals, as a range input's value string reads it.
pub(in crate::ui) fn round_to_step(v: f64, step: f64) -> f64 {
    let decimals = format!("{step}").split('.').nth(1).map_or(0, str::len) as i32;
    let k = 10f64.powi(decimals);
    (v * k).round() / k
}

pub(in crate::ui) fn switch(ui: &Ui, rect: Rect, id: Id, on: bool) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    let t = ease(anim(ui.ctx(), id.with("knob"), on, 0.18));
    let rect = Rect::from_center_size(rect.center(), SWITCH_SIZE);
    if t < 1.0 {
        ui.painter()
            .rect_filled(rect, 11.0, rgba(255, 255, 255, 0.16 * (1.0 - t)));
    }
    if t > 0.0 {
        paint_switch_gradient(ui, rect, t);
    }
    let knob = pos2(rect.left() + 3.0 + 8.0 + 16.0 * t, rect.center().y);
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), 9.0, rgba(0, 0, 0, 0.3));
    ui.painter().circle_filled(knob, 8.0, Color32::WHITE);
    r
}

/// A fan of the pill's outline coloured by x, with a one-pixel soft edge (a hard edge stair-steps at 1x).
fn paint_switch_gradient(ui: &Ui, rect: Rect, alpha: f32) {
    let feather = 1.0 / ui.ctx().pixels_per_point();
    let mut mesh = egui::Mesh::default();
    let n = 24;
    let c = rect.center();
    mesh.colored_vertex(c, gradient_at(0.5, alpha));
    let mut outline = Vec::new();
    for (cx, from) in [(rect.left() + 11.0, 0.5), (rect.right() - 11.0, 1.5)] {
        for i in 0..=n {
            let a = std::f32::consts::PI * (from + i as f32 / n as f32);
            outline.push((pos2(cx, c.y), vec2(a.cos(), a.sin())));
        }
    }
    for (centre, normal) in &outline {
        let p = *centre + *normal * (11.0 - feather / 2.0);
        mesh.colored_vertex(p, gradient_at((p.x - rect.left()) / rect.width(), alpha));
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
        mesh.add_triangle(1 + i, 1 + m + i, 1 + j);
        mesh.add_triangle(1 + j, 1 + m + i, 1 + m + j);
    }
    ui.painter().add(mesh);
}

fn gradient_at(x: f32, alpha: f32) -> Color32 {
    let a = style::ACCENT2;
    let b = style::ACCENT;
    let l = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * x.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b())).gamma_multiply(alpha)
}

pub(in crate::ui) fn segmented(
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

#[allow(clippy::too_many_arguments)]
pub(in crate::ui) fn segmented_wrap(
    ui: &Ui,
    pos: Pos2,
    id: Id,
    labels: &[&str],
    chosen: usize,
    accent: bool,
    size: f32,
    max_w: f32,
) -> (Rect, Option<usize>) {
    let segmented = segmented_off(
        ui,
        pos,
        id,
        Segments {
            labels,
            chosen,
            accent,
            size,
            max_w,
            off: &[],
        },
    );
    (segmented.rect, segmented.clicked)
}

pub(in crate::ui) struct Segments<'a> {
    pub labels: &'a [&'a str],
    pub chosen: usize,
    pub accent: bool,
    pub size: f32,
    pub max_w: f32,
    /// `off[i]`: why label i can't be picked (its hover text).
    pub off: &'a [Option<&'a str>],
}

pub(in crate::ui) struct Segmented {
    pub rect: Rect,
    pub clicked: Option<usize>,
    /// The pointer is on a label that can't be picked.
    pub on_off: bool,
}

pub(in crate::ui) fn segmented_off(ui: &Ui, pos: Pos2, id: Id, segments: Segments) -> Segmented {
    let Segments {
        labels,
        chosen,
        accent,
        size,
        max_w,
        off,
    } = segments;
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
    let (mut clicked, mut on_off) = (None, false);
    for (i, (l, w)) in labels.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(places[i], vec2(*w, h));
        let on = i == chosen;
        if let Some(why) = off.get(i).copied().flatten() {
            let resp = ui.interact(r, id.with(i), Sense::hover());
            on_off |= resp.hovered();
            let (bg, fg) = if on {
                (rgba(255, 255, 255, 0.14), Color32::WHITE)
            } else {
                (Color32::TRANSPARENT, style::DIM)
            };
            ui.painter().rect_filled(r, 8.0, bg.gamma_multiply(0.55));
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                l,
                f.clone(),
                fg.gamma_multiply(0.55),
            );
            probe(ui, || format!("seg-off:{l}:{why}"), r, Some(on));
            let _ = resp.on_hover_text(why);
            continue;
        }
        let resp = ui.interact(r, id.with(i), Sense::CLICK);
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
            .text(r.center(), Align2::CENTER_CENTER, l, f.clone(), fg);
        probe(ui, || format!("seg:{l}"), r, Some(on));
        let keys = focus::item(ui, resp.id, r, 8.0, resp.clicked());
        if resp.clicked() || keys.activate() {
            clicked = Some(i);
        }
    }
    Segmented {
        rect: total,
        clicked,
        on_off,
    }
}

pub(in crate::ui) fn activated(r: &Response) -> bool {
    r.clicked() || focus::activated(r.id)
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

pub(in crate::ui) fn pill(
    ui: &Ui,
    rect: Rect,
    id: Id,
    label: &str,
    on: bool,
    size: f32,
) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    let _ = focus::item(ui, r.id, rect, rect.height() / 2.0, r.clicked());
    ui.painter()
        .rect_filled(rect, rect.height() / 2.0, pill_fill(&r, on));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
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

pub(in crate::ui) fn pill_bold(
    ui: &Ui,
    rect: Rect,
    id: Id,
    label: &str,
    on: bool,
    size: f32,
) -> Response {
    let r = ui.interact(rect, id, Sense::CLICK);
    ui.painter()
        .rect_filled(rect, rect.height() / 2.0, pill_fill(&r, on));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font(size, Weight::Bold),
        if on { Color32::WHITE } else { style::TEXT },
    );
    r
}
