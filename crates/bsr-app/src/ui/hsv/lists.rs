use bsr_shell_core::json::Json;
use bsr_shell_hud::hsv::{self, Gameplay};
use bsr_shell_hud::hsvedit::{self as e, ListSpec, TokenSet};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::config_json::{
    child_mut, css, list_mut, opaque, remove, rgb_bytes, set, text_of, write_color,
};
use super::controls::{button, button_w, field, Flow};
use super::HsvUi;
use crate::ui::hsvpreview::{score_opts, Preview, BG};
use crate::ui::icons::Icons;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, pill, range, switch, text_width};

const REGION_TINTS: [Color32; 6] = [
    Color32::from_rgb(0x44, 0x52, 0x7a),
    Color32::from_rgb(0x5a, 0x4a, 0x7a),
    Color32::from_rgb(0x3f, 0x6e, 0x5e),
    Color32::from_rgb(0x76, 0x64, 0x3f),
    Color32::from_rgb(0x76, 0x42, 0x52),
    Color32::from_rgb(0x3f, 0x6a, 0x76),
];

impl HsvUi {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn list_editor(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &'static str,
        stats: Option<&crate::app::hsv::HsvStats>,
        pending: bool,
        italics: bool,
        changed: &mut bool,
    ) {
        let l = e::list_spec(key);
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            l.title,
            font(13.0, Weight::Semibold),
            style::TEXT,
        );
        let hint_h = hint(ui, pos2(x, *y + 18.0), w - 100.0, l.hint, style::FAINT);
        let head_y = *y;
        *y += 18.0 + hint_h + 6.0;
        let Some(list) = wk
            .json
            .get(key)
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
        else {
            let label = l.token.and_then(e::token).map_or("", |t| t.label);
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                &if l.colored {
                    "No regions.".to_owned()
                } else {
                    format!("Left out: the “{label}” part shows nothing.")
                },
                style::FAINT,
            ) + 4.0;
            if !ro
                && button(
                    ui,
                    icons,
                    x,
                    *y,
                    None,
                    "Add regions",
                    &format!("addRegions:{key}"),
                    true,
                )
                .1
            {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, key, Json::Arr(vec![l.new_region()]));
                    *changed = true;
                }
            }
            *y += 44.0;
            return;
        };
        let values = stats.map(|s| s.values(l.cuts, l.value));
        let zoom = *self.zoom.entry(key).or_insert(true);
        let v = e::view_of(l, &list, values.as_deref(), zoom);
        if v.zoomable {
            let label = if v.zoomed { "Whole range" } else { "Zoom in" };
            let f = font(12.0, Weight::Regular);
            let zr = Rect::from_min_size(
                pos2(x + w - text_width(ui, label, &f) - 20.0, head_y),
                vec2(text_width(ui, label, &f) + 20.0, 24.0),
            );
            if widgets::activated(&pill(
                ui,
                zr,
                Id::unique(("hsv-zoom", key)),
                label,
                false,
                12.0,
            )) {
                self.zoom.insert(key, !v.zoomed);
            }
            widgets::probe(ui, || format!("hsv:zoom:{key}"), zr, Some(v.zoomed));
        }
        let mut sel = self
            .selected_region
            .get(key)
            .copied()
            .filter(|i| *i < list.len())
            .unwrap_or(0);
        if list.is_empty() {
            sel = usize::MAX;
        }
        let hist = Rect::from_min_size(pos2(x, *y), vec2(w, 30.0));
        let bar = Rect::from_min_size(pos2(x, hist.bottom() + 2.0), vec2(w, 28.0));
        let pct = |val: f64| {
            bar.left() + ((((val - v.min) / v.step / v.cells).clamp(0.0, 1.0)) as f32) * bar.width()
        };
        let cell_at = |px: f32, round: bool| {
            let f = (((px - bar.left()) / bar.width().max(1.0)).clamp(0.0, 1.0)) as f64 * v.cells;
            let k = if round { f.round() } else { f.floor() }.min(v.cells - 1.0);
            v.cell_value(k)
        };
        let color_of = |val: f64| e::color_at(&list, val);
        if let Some(vals) = &values {
            let mut counts = vec![0usize; v.cells.max(1.0) as usize];
            for val in vals {
                if *val < v.min {
                    continue;
                }
                let k = (((*val - v.min) / v.step + 1e-9).floor() as usize).min(counts.len() - 1);
                counts[k] += 1;
            }
            let top = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
            let bw = hist.width() / counts.len() as f32;
            for (k, c) in counts.iter().enumerate() {
                if *c == 0 {
                    continue;
                }
                let bh = ((*c as f32 / top).sqrt() * (hist.height() - 2.0)).max(2.0);
                let col = if l.colored {
                    css(&color_of(v.cell_value(k as f64)))
                } else {
                    rgba(255, 255, 255, 0.75)
                };
                let inset = if bw > 3.0 { 0.5 } else { 0.0 };
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        pos2(hist.left() + k as f32 * bw + inset, hist.bottom() - bh),
                        vec2((bw - 2.0 * inset).max(1.0), bh),
                    ),
                    0.0,
                    col,
                );
            }
        }
        ui.painter()
            .rect_filled(bar, 6.0, rgba(255, 255, 255, 0.04));
        let regs = e::regions(&list, l.max);
        let count = |from: f64, to: f64| {
            values
                .as_ref()
                .map(|vals| vals.iter().filter(|x| **x >= from && **x < to).count())
        };
        let label_in = |ui: &egui::Ui, r: Rect, texts: &[String]| {
            let f = font(10.5, Weight::Semibold);
            if let Some(t) = texts
                .iter()
                .find(|t| text_width(ui, t, &f) + 6.0 < r.width())
            {
                ui.painter()
                    .text(r.center(), Align2::CENTER_CENTER, t, f, Color32::WHITE);
            }
        };
        let low = regs.first().map_or(f64::INFINITY, |r| r.from);
        if low > v.min {
            let r = Rect::from_min_max(bar.min, pos2(pct(low), bar.bottom()));
            ui.painter().rect_filled(r, 6.0, rgba(255, 255, 255, 0.06));
            let n = count(f64::NEG_INFINITY, low);
            label_in(
                ui,
                r,
                &n.map_or_else(
                    || vec!["none".to_owned()],
                    |n| vec![format!("none · {n}"), n.to_string()],
                ),
            );
        }
        let mut select = None;
        let mut split = None;
        for (k, r) in regs.iter().enumerate() {
            if r.to <= v.min {
                continue;
            }
            let rr =
                Rect::from_min_max(pos2(pct(r.from), bar.top()), pos2(pct(r.to), bar.bottom()));
            let item = &list[r.index];
            if l.colored {
                let c = css(&color_of(r.from));
                if item.get("fade").is_some_and(Json::truthy) && r.index > 0 {
                    let c2 = css(&hsv::read_color(list[r.index - 1].get("color")));
                    let mut m = egui::Mesh::default();
                    let i0 = m.vertices.len() as u32;
                    for (p, c) in [
                        (rr.left_top(), c),
                        (rr.right_top(), c2),
                        (rr.left_bottom(), c),
                        (rr.right_bottom(), c2),
                    ] {
                        m.vertices.push(egui::epaint::Vertex {
                            pos: p,
                            uv: egui::epaint::WHITE_UV,
                            color: c,
                        });
                    }
                    m.indices
                        .extend_from_slice(&[i0, i0 + 1, i0 + 2, i0 + 2, i0 + 1, i0 + 3]);
                    ui.painter().add(egui::Shape::mesh(m));
                } else {
                    ui.painter().rect_filled(rr, 0.0, c);
                }
            } else {
                ui.painter()
                    .rect_filled(rr, 0.0, REGION_TINTS[k % REGION_TINTS.len()]);
            }
            let n = count(r.from, r.to);
            let from = if r.from < v.min {
                "◂".to_owned()
            } else {
                l.format_value(r.from)
            };
            let dark = l.colored && {
                let c = color_of(r.from);
                0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] > 0.6
            };
            let f = font(10.5, Weight::Semibold);
            let texts = n.map_or_else(
                || vec![from.clone()],
                |n| vec![format!("{from} · {n}"), n.to_string()],
            );
            if let Some(t) = texts
                .iter()
                .find(|t| text_width(ui, t, &f) + 6.0 < rr.width())
            {
                ui.painter().text(
                    rr.center(),
                    Align2::CENTER_CENTER,
                    t,
                    f,
                    if dark {
                        Color32::from_rgb(0x10, 0x10, 0x18)
                    } else {
                        Color32::WHITE
                    },
                );
            }
            if r.index == sel {
                ui.painter().rect_stroke(
                    rr.shrink(1.0),
                    2.0,
                    Stroke::new(2.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
            let resp = ui.interact(rr, Id::unique(("hsv-region", key, r.index)), Sense::CLICK);
            let upper = if r.index > 0 {
                if l.step >= 1.0 {
                    format!(
                        " to {}",
                        l.format_value(e::to_number(list[r.index - 1].get("threshold")) - 1.0)
                    )
                } else {
                    format!(
                        " to below {}",
                        l.format_value(e::to_number(list[r.index - 1].get("threshold")))
                    )
                }
            } else {
                String::new()
            };
            let resp = resp.on_hover_text(format!(
                "{} and up{upper}{}",
                l.format_value(r.from),
                n.map_or(String::new(), |n| format!(
                    ": {n} cut{}",
                    if n == 1 { "" } else { "s" }
                ))
            ));
            widgets::probe(
                ui,
                || format!("hsv:region:{key}:{}", r.index),
                rr,
                Some(r.index == sel),
            );
            if resp.double_clicked() && !ro {
                if let Some(p) = resp.interact_pointer_pos() {
                    let val = cell_at(p.x, false);
                    if val > r.from && val < r.to {
                        split = Some((r.index, val));
                    }
                }
            } else if resp.clicked() {
                select = Some(r.index);
            }
        }
        let mut moved = None;
        if !ro {
            for r in &regs {
                if r.from < v.min || r.from > v.max {
                    continue;
                }
                let hx = pct(r.from);
                let hr = Rect::from_center_size(
                    pos2(hx, bar.center().y),
                    vec2(10.0, bar.height() + 8.0),
                );
                let resp = ui.interact(hr, Id::unique(("hsv-handle", key, r.index)), Sense::DRAG);
                let dragging = self.boundary_drag.filter(|d| d.0 == key && d.1 == r.index);
                let shown = dragging.map_or(hx, |d| pct(d.2));
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        pos2(shown, bar.center().y),
                        vec2(4.0, bar.height() + 6.0),
                    ),
                    2.0,
                    Color32::WHITE,
                );
                ui.painter().rect_stroke(
                    Rect::from_center_size(
                        pos2(shown, bar.center().y),
                        vec2(4.0, bar.height() + 6.0),
                    ),
                    2.0,
                    Stroke::new(1.0, rgba(0, 0, 0, 0.5)),
                    StrokeKind::Outside,
                );
                widgets::probe(ui, || format!("hsv:handle:{key}:{}", r.index), hr, None);
                let keys = crate::ui::focus::item(
                    ui,
                    Id::unique(("hsv-handle", key, r.index)),
                    hr,
                    2.0,
                    false,
                );
                let d: f64 = keys
                    .0
                    .iter()
                    .map(|k| match k {
                        crate::ui::focus::Key::Left | crate::ui::focus::Key::Down => -1.0,
                        crate::ui::focus::Key::Right | crate::ui::focus::Key::Up => 1.0,
                        _ => 0.0,
                    })
                    .sum();
                if !keys.0.is_empty()
                    && crate::ui::focus::PROBE_KEYS.load(std::sync::atomic::Ordering::Relaxed)
                {
                    println!(
                        "{}",
                        serde_json::json!({"event": "hsvKeys", "handle": format!("{key}:{}", r.index), "keys": format!("{:?}", keys.0), "from": r.from, "step": l.step})
                    );
                }
                if d != 0.0 && moved.is_none() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    let next = e::move_threshold(
                        &list,
                        r.index,
                        r.from + d * l.step * if shift { 5.0 } else { 1.0 },
                        l.step,
                    );
                    if e::to_number(next[r.index].get("threshold"))
                        != e::to_number(list[r.index].get("threshold"))
                    {
                        moved = Some(next);
                    }
                }
                if resp.dragged() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        let next = e::move_threshold(&list, r.index, cell_at(p.x, true), l.step);
                        let t = e::to_number(next[r.index].get("threshold"));
                        self.boundary_drag = Some((key, r.index, t));
                        let tip = l.format_value(t);
                        ui.painter().text(
                            pos2(pct(t), bar.top() - 2.0),
                            Align2::CENTER_BOTTOM,
                            tip,
                            font(11.0, Weight::Semibold),
                            Color32::WHITE,
                        );
                    }
                }
                if resp.drag_stopped() {
                    if let Some((_, i, t)) = self.boundary_drag.take() {
                        if t != e::to_number(list[i].get("threshold")) {
                            moved = Some(e::move_threshold(&list, i, t, l.step));
                        }
                    }
                }
            }
        }
        if self.boundary_drag.is_none() {
            if let Some(p) = ui
                .ctx()
                .pointer_hover_pos()
                .filter(|p| bar.contains(*p) || hist.contains(*p))
            {
                let val = cell_at(p.x, false);
                let i = e::region_at(&list, val);
                let n = values.as_ref().map(|vals| {
                    vals.iter()
                        .filter(|x| {
                            if l.step >= 1.0 {
                                bsr_shell_core::number::js_round(**x) == val
                            } else {
                                **x >= val && **x < val + l.step
                            }
                        })
                        .count()
                });
                let tip = format!(
                    "{}{}{}",
                    l.format_value(val),
                    n.map_or(String::new(), |n| format!(
                        " · {n} cut{}",
                        if n == 1 { "" } else { "s" }
                    )),
                    if i.is_none() { " · no region" } else { "" }
                );
                let f = font(11.0, Weight::Semibold);
                let tw = text_width(ui, &tip, &f) + 10.0;
                let tx = (pct(val + v.step / 2.0) - tw / 2.0).clamp(bar.left(), bar.right() - tw);
                let tr = Rect::from_min_size(pos2(tx, hist.top() - 2.0), vec2(tw, 18.0));
                ui.painter().rect_filled(tr, 6.0, rgba(0, 0, 0, 0.85));
                ui.painter()
                    .text(tr.center(), Align2::CENTER_CENTER, tip, f, Color32::WHITE);
            }
        }
        widgets::probe(ui, || format!("hsv:bar:{key}"), bar, Some(v.zoomed));
        let sy = bar.bottom() + 3.0;
        let mut ticks = vec![v.min];
        ticks.extend(
            regs.iter()
                .filter(|r| r.from > v.min && r.from <= v.max)
                .map(|r| r.from),
        );
        let mut last = f32::NEG_INFINITY;
        for t in ticks {
            let p = (pct(t) - bar.left()) / bar.width() * 100.0;
            if p - last < 7.0 || p > 93.0 {
                continue;
            }
            ui.painter().text(
                pos2(pct(t), sy),
                if p == 0.0 {
                    Align2::LEFT_TOP
                } else {
                    Align2::CENTER_TOP
                },
                l.format_value(t),
                font(10.0, Weight::Regular),
                style::FAINT,
            );
            last = p;
        }
        ui.painter().text(
            pos2(bar.right(), sy),
            Align2::RIGHT_TOP,
            l.format_value(v.max),
            font(10.0, Weight::Regular),
            style::FAINT,
        );
        *y = sy + 16.0;
        if !ro {
            *y += hint(ui, pos2(x, *y), w, "Drag a white boundary to move it, double-click inside a region to split it there, click a region to edit it below.", style::FAINT) + 4.0;
        }
        if let Some(note) = e::coverage(Some(&Json::Arr(list.clone())), l.min, l.colored) {
            *y += hint(ui, pos2(x, *y), w, &note, style::FAINT) + 4.0;
        }
        if let Some(vals) = &values {
            let what = if l.gameplay == Gameplay::ChainHead {
                "chain head cuts"
            } else {
                "cuts"
            };
            let below = if v.zoomed {
                vals.iter().filter(|x| **x < v.min).count()
            } else {
                0
            };
            let t = if vals.is_empty() {
                format!("This replay has no {what} to show.")
            } else {
                format!("Above the bar: this replay’s {} {what}; each region shows how many fall in it{}.", vals.len(), if below > 0 { format!(" ({below} below {}, off the zoomed bar)", l.format_value(v.min)) } else { String::new() })
            };
            *y += hint(ui, pos2(x, *y), w, &t, style::FAINT) + 4.0;
        } else if pending {
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                "Counting this replay’s cuts...",
                style::FAINT,
            ) + 4.0;
        }
        if !ro
            && list.is_empty()
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                "Add a region",
                &format!("addRegion:{key}"),
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                if let Some(a) = list_mut(&mut wk.json, key) {
                    a.push(l.new_region());
                }
                *changed = true;
            }
        }
        if list.is_empty() && !ro {
            *y += 38.0;
        }
        if let Some(i) = select {
            self.selected_region.insert(key, i);
            sel = i;
        }
        let mut next = moved;
        if let Some((i, val)) = split {
            next = Some(e::split_region(&list, i, val));
        }
        if let Some(nl) = next {
            if let Some(wk) = &mut self.work {
                set(&mut wk.json, key, Json::Arr(nl));
                *changed = true;
            }
            return;
        }
        if sel < list.len() {
            self.region_editor(ui, icons, y, x, w, key, l, sel, italics, changed);
        }
        if !ro
            && !l.colored
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                "Leave this part out",
                &format!("leave:{key}"),
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                remove(&mut wk.json, key);
                *changed = true;
            }
        }
        if !ro && !l.colored {
            *y += 38.0;
        }
        *y += 10.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn region_editor(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &'static str,
        l: &'static ListSpec,
        i: usize,
        italics: bool,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        let json = wk.json.clone();
        let Some(list) = json.get(key).and_then(Json::as_array).map(<[Json]>::to_vec) else {
            return;
        };
        let item = list[i].clone();
        let e::RegionNumbers {
            middle: mid,
            can_split,
            upper,
        } = l.region_numbers(&list, i);
        let top = *y;
        *y += 6.0;
        let f = font(13.0, Weight::Regular);
        let label = if i == 0 {
            "Top region: from"
        } else {
            "Region from"
        };
        let lw = text_width(ui, label, &f);
        let mut flow = Flow::new(x + 10.0, x + w - 10.0, *y, 8.0, 34.0);
        let at = flow.place(lw + 8.0 + 64.0);
        ui.painter().text(
            pos2(at.x, at.y + 14.0),
            Align2::LEFT_CENTER,
            label,
            f.clone(),
            style::TEXT,
        );
        let nr = Rect::from_min_size(pos2(at.x + lw + 8.0, at.y), vec2(64.0, 28.0));
        let th = e::to_number(item.get("threshold"));
        let nk = format!("{key}:{i}:threshold");
        if let Some(v) = self.number(ui, nr, &nk, th, !ro) {
            if let Some(wk) = &mut self.work {
                set(
                    &mut wk.json,
                    key,
                    Json::Arr(e::move_threshold(&list, i, v, l.step)),
                );
                *changed = true;
            }
        }
        widgets::probe(ui, || "hsv:threshold".into(), nr, None);
        let at = flow.place(text_width(ui, &upper, &f));
        ui.painter().text(
            pos2(at.x, at.y + 14.0),
            Align2::LEFT_CENTER,
            &upper,
            f.clone(),
            style::DIM,
        );
        if !ro {
            let at = flow.place(button_w(ui, "Split", false));
            let (_, s) = button(ui, icons, at.x, at.y, None, "Split", "split", can_split);
            if s {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, key, Json::Arr(e::split_region(&list, i, mid)));
                    *changed = true;
                }
            }
            let removable = list.len() > usize::from(l.colored);
            let at = if removable {
                flow.place(button_w(ui, "Remove", false))
            } else {
                pos2(0.0, 0.0)
            };
            if removable && button(ui, icons, at.x, at.y, None, "Remove", "removeRegion", true).1 {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, key, Json::Arr(e::remove_region(&list, i)));
                    self.selected_region.insert(key, i.saturating_sub(1));
                    *changed = true;
                }
            }
        }
        *y = flow.y + 36.0;
        if l.colored {
            let col = hsv::read_color(item.get("color"));
            let mut rgb = rgb_bytes(col);
            ui.painter().text(
                pos2(x + 10.0, *y + 14.0),
                Align2::LEFT_CENTER,
                "Color",
                f.clone(),
                style::TEXT,
            );
            let cr = Rect::from_min_size(pos2(x + 60.0, *y + 2.0), vec2(40.0, 24.0));
            widgets::probe(ui, || "hsv:color".into(), cr, None);
            let picked = !ro && widgets::colour_input(ui, cr, &mut rgb);
            if ro {
                ui.painter().rect_filled(
                    cr.shrink2(vec2(4.0, 2.0)),
                    4.0,
                    Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                );
            }
            if picked {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        write_color(&mut a[i], rgb);
                    }
                    *changed = true;
                }
            }
            let right = x + w - 10.0;
            let (mut cx, mut cy) = (x + 100.0, *y);
            let mut place = |gw: f32| {
                if cx + 12.0 + gw > right {
                    cx = x + 10.0;
                    cy += 30.0;
                } else {
                    cx += 12.0;
                }
                let at = pos2(cx, cy);
                cx += gw;
                at
            };
            let pct_w = text_width(ui, "100%", &font(11.0, Weight::Regular));
            let at = place(152.0 + pct_w);
            self.opacity(ui, at, key, i, None, &text_of(&item), ro, changed);
            let above = (i > 0).then(|| hsv::read_color(list[i - 1].get("color")));
            let label = if above.is_some() {
                "fade into"
            } else {
                "fade (not the top region)"
            };
            let lf = font(12.0, Weight::Regular);
            let lw = text_width(ui, label, &lf);
            let at = place(38.0 + 6.0 + lw + if above.is_some() { 20.0 } else { 0.0 });
            *y = cy;
            let fade = item.get("fade").is_some_and(Json::truthy);
            let fr = Rect::from_min_size(pos2(at.x, *y + 3.0), vec2(38.0, 22.0));
            let sw = switch(ui, fr, Id::unique(("hsv-fade", key, i)), fade);
            widgets::probe(ui, || "hsv:fade".into(), fr, Some(fade));
            ui.painter().text(
                pos2(fr.right() + 6.0, *y + 14.0),
                Align2::LEFT_CENTER,
                label,
                lf,
                if above.is_some() {
                    style::TEXT
                } else {
                    style::FAINT
                },
            );
            if let Some(a) = above {
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        pos2(fr.right() + 6.0 + lw + 6.0, *y + 7.0),
                        vec2(14.0, 14.0),
                    ),
                    3.0,
                    css(&a),
                );
            }
            if sw.clicked() && !ro && above.is_some() {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        set(&mut a[i], "fade", Json::Bool(!fade));
                    }
                    *changed = true;
                }
            }
            *y += 34.0;
        }
        let ctx_name = if l.time_dependence {
            TokenSet::TimeDependence
        } else if l.colored {
            e::token_set_for(&json)
        } else {
            TokenSet::Plain
        };
        if l.colored && ctx_name == TokenSet::Plain {
            *y += hint(ui, pos2(x + 10.0, *y), w - 20.0, "In this display mode the text shows as written: the score’s parts are filled in only with “Your format”.", style::FAINT) + 4.0;
        }
        let at = l.min.max(l.max.min(e::to_number(item.get("threshold"))));
        let caption = if l.colored {
            format!("Its text, at {}", l.format_value(at))
        } else {
            "Its text".to_owned()
        };
        let bkey = format!("{key}:{i}");
        let json2 = json.clone();
        let gameplay = l.gameplay;
        let preview = move |p: &Preview, painter: &egui::Painter, r: Rect, text: &str| {
            if l.colored {
                let mut j = json2.clone();
                if let Some(a) = list_mut(&mut j, key) {
                    set(&mut a[i], "text", Json::str(text));
                }
                if let Some(c) = hsv::load_config(&j).config {
                    let (t, color) = hsv::judge(&c, &e::sample_at(at, gameplay, 0.12));
                    p.draw_text(
                        painter,
                        r,
                        &t,
                        opaque(color),
                        &score_opts(italics),
                        300.0,
                        6.0,
                        Some(BG),
                    );
                }
            } else {
                let t = if l.time_dependence {
                    e::time_dependence_preview(text, &json2)
                } else {
                    text.to_owned()
                };
                p.draw_text(
                    painter,
                    r,
                    &t,
                    [1.0; 4],
                    &score_opts(italics),
                    300.0,
                    6.0,
                    Some(BG),
                );
            }
        };
        if let Some(t) = self.text_builder(
            ui,
            icons,
            y,
            x + 10.0,
            w - 20.0,
            &bkey,
            &text_of(&item),
            ctx_name,
            &caption,
            ro,
            &preview,
        ) {
            if let Some(wk) = &mut self.work {
                if let Some(a) = list_mut(&mut wk.json, key) {
                    set(&mut a[i], "text", Json::Str(t));
                }
                *changed = true;
            }
        }
        *y += 6.0;
        ui.painter().rect_stroke(
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
            10.0,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        *y += 8.0;
    }

    pub(super) fn number(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        key: &str,
        value: f64,
        enabled: bool,
    ) -> Option<f64> {
        let id = Id::unique(("hsv-num", key));
        let focused = ui.memory(|m| m.has_focus(id));
        let mut text = if focused {
            self.typed_numbers
                .get(key)
                .cloned()
                .unwrap_or_else(|| bsr_shell_core::number::js_number(value))
        } else {
            bsr_shell_core::number::js_number(value)
        };
        let resp = field(ui, r, &mut text, id, enabled);
        self.typed_numbers.insert(key.to_owned(), text.clone());
        if resp.lost_focus() {
            self.typed_numbers.remove(key);
            let v = e::to_number(Some(&Json::Str(text)));
            if v.is_finite() && v != value {
                return Some(v);
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn opacity(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        key: &str,
        i: usize,
        single: Option<&str>,
        text: &str,
        ro: bool,
        changed: &mut bool,
    ) {
        let value = e::opacity_of(text);
        ui.painter().text(
            pos2(at.x, at.y + 14.0),
            Align2::LEFT_CENTER,
            "opacity",
            font(12.0, Weight::Regular),
            style::DIM,
        );
        let sr = Rect::from_min_size(pos2(at.x + 50.0, at.y + 3.0), vec2(96.0, 22.0));
        let id = Id::unique(("hsv-opacity", key, i));
        widgets::probe(ui, || "hsv:opacity".into(), sr, None);
        let nv = range(ui, sr, id, value, 0.0, 255.0, 1.0);
        ui.painter().text(
            pos2(sr.right() + 6.0, at.y + 14.0),
            Align2::LEFT_CENTER,
            format!("{}%", ((value / 255.0) * 100.0).round()),
            font(11.0, Weight::Regular),
            style::DIM,
        );
        if let (Some(v), false) = (nv, ro) {
            let t = e::with_opacity(text, v as u32);
            if let Some(wk) = &mut self.work {
                match single {
                    Some(k) => {
                        if let Some(d) = child_mut(&mut wk.json, k) {
                            set(d, "text", Json::Str(t));
                        }
                    }
                    None => {
                        if let Some(a) = list_mut(&mut wk.json, key) {
                            set(&mut a[i], "text", Json::Str(t));
                        }
                    }
                }
                *changed = true;
            }
        }
    }
}
