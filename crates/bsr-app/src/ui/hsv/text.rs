use bsr_shell_core::json::Json;
use bsr_shell_hud::hsv::{self, Gameplay};
use bsr_shell_hud::hsvedit::{self as e, Item, Style, StyleValue, TokenSet};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::config_json::{child_mut, opaque, remove, rgb_bytes, set, text_of, write_color};
use super::controls::{button, field, Flow};
use super::{ChipDrag, HsvUi};
use crate::ui::hsvpreview::{score_opts, Preview, BG};
use crate::ui::icons::Icons;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, dropdown, hint, pill, text_width};

const SIZES: [u32; 9] = [50, 70, 80, 100, 120, 150, 200, 250, 300];
const CHIP_DRAG_START: f32 = 6.0;

impl HsvUi {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_builder(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &str,
        text: &str,
        ctx: TokenSet,
        caption: &str,
        ro: bool,
        preview: &dyn Fn(&Preview, &egui::Painter, Rect, &str),
    ) -> Option<String> {
        let allowed = ctx.letters();
        let mut items = e::parse(text, ctx);
        let mut sel = self
            .chip_selections
            .get(key)
            .filter(|(r, t)| t == text && r[1] < items.len())
            .map(|(r, _)| *r);
        let mut out: Option<String> = None;
        let f = font(12.0, Weight::Regular);
        let chips_id = Id::unique(("hsv-chips", key));
        let top = *y;
        let mut cx = x + 6.0;
        let mut cy = *y + 6.0;
        let mut rects = Vec::new();
        for it in &items {
            let known = !matches!(it, Item::Token(v) if !allowed.contains(&v.as_str()));
            let label = if known || !matches!(it, Item::Token(_)) {
                let l = e::label(it);
                if l.is_empty() {
                    "␣".to_owned()
                } else {
                    l
                }
            } else {
                format!("%{}", it.value())
            };
            let cw = text_width(ui, &label, &f) + 16.0;
            if cx + cw > x + w - 6.0 && cx > x + 6.0 {
                cx = x + 6.0;
                cy += 28.0;
            }
            rects.push((
                Rect::from_min_size(pos2(cx, cy), vec2(cw, 24.0)),
                label,
                known,
            ));
            cx += cw + 4.0;
        }
        let chips_h = (cy + 28.0 + 6.0 - top).max(36.0);
        let area = Rect::from_min_size(pos2(x, top), vec2(w, chips_h));
        let area_resp = ui.interact(area, chips_id, Sense::CLICK);
        let chip_id = |k: usize| Id::unique(("hsv-chip", key, k));
        let box_keys = crate::ui::focus::item(ui, chips_id, area, 8.0, area_resp.clicked());
        if !box_keys.0.is_empty()
            && crate::ui::focus::PROBE_KEYS.load(std::sync::atomic::Ordering::Relaxed)
        {
            println!(
                "{}",
                serde_json::json!({"event": "hsvKeys", "chips": key, "keys": format!("{:?}", box_keys.0), "selection": format!("{sel:?}")})
            );
        }
        let focused = crate::ui::focus::focused()
            .is_some_and(|f| f == chips_id || (0..rects.len()).any(|k| f == chip_id(k)));
        let mut move_keys: Vec<crate::ui::focus::Key> = box_keys
            .0
            .iter()
            .filter(|k| {
                matches!(
                    k,
                    crate::ui::focus::Key::AltLeft | crate::ui::focus::Key::AltRight
                )
            })
            .cloned()
            .collect();
        ui.painter().rect_filled(area, 8.0, rgba(0, 0, 0, 0.25));
        ui.painter().rect_stroke(
            area,
            8.0,
            Stroke::new(
                1.0,
                if focused {
                    rgba(232, 49, 125, 0.5)
                } else {
                    style::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        widgets::probe(ui, || format!("hsv:chips:{key}"), area, Some(focused));
        if items.is_empty() {
            ui.painter().text(
                pos2(x + 10.0, top + chips_h / 2.0),
                Align2::LEFT_CENTER,
                if ro {
                    "Empty"
                } else {
                    "Empty: add parts below."
                },
                f.clone(),
                style::FAINT,
            );
        }
        let shift = ui.input(|i| i.modifiers.shift);
        for (k, (r, label, known)) in rects.iter().enumerate() {
            let it = &items[k];
            let on = sel.is_some_and(|s| k >= s[0] && k <= s[1]);
            let resp = ui.interact(*r, chip_id(k), Sense::CLICK | Sense::DRAG);
            let chip_keys = crate::ui::focus::item(ui, chip_id(k), *r, 6.0, resp.clicked());
            move_keys.extend(
                chip_keys
                    .0
                    .iter()
                    .filter(|k| {
                        matches!(
                            k,
                            crate::ui::focus::Key::AltLeft | crate::ui::focus::Key::AltRight
                        )
                    })
                    .cloned(),
            );
            let (bg, fg) = match it {
                Item::Token(_) if *known => (rgba(142, 84, 233, 0.35), Color32::WHITE),
                Item::Token(_) => (rgba(255, 255, 255, 0.06), style::FAINT),
                Item::Tag(_) => (rgba(64, 160, 200, 0.28), style::TEXT),
                Item::Text(_) => (rgba(255, 255, 255, 0.1), style::TEXT),
            };
            ui.painter().rect_filled(
                *r,
                6.0,
                if resp.hovered() {
                    bg.gamma_multiply(1.4)
                } else {
                    bg
                },
            );
            if on {
                ui.painter().rect_stroke(
                    *r,
                    6.0,
                    Stroke::new(2.0, style::ACCENT),
                    StrokeKind::Inside,
                );
            }
            ui.painter()
                .text(r.center(), Align2::CENTER_CENTER, label, f.clone(), fg);
            widgets::probe(ui, || format!("hsv:chip:{key}:{k}"), *r, Some(on));
            if resp.drag_started() && !ro {
                let range = sel.filter(|s| k >= s[0] && k <= s[1]).unwrap_or([k, k]);
                self.chip_drag = Some(ChipDrag {
                    key: key.to_owned(),
                    range,
                    from: resp.interact_pointer_pos().unwrap_or(r.center()),
                    dragging: false,
                    gap: None,
                });
            }
            if resp.clicked() || chip_keys.activate() {
                sel = match sel {
                    Some(s) if shift => Some([s[0].min(k), s[1].max(k)]),
                    Some(s) if s == [k, k] => None,
                    _ => Some([k, k]),
                };
            }
        }
        let gap_at = |p: egui::Pos2| -> usize {
            for (k, (r, _, _)) in rects.iter().enumerate() {
                if p.y < r.top() - 3.0 {
                    return k;
                }
                if p.y <= r.bottom() + 3.0 && p.x < r.center().x {
                    return k;
                }
            }
            rects.len()
        };
        let mut drop = None;
        if let Some(d) = self.chip_drag.as_mut().filter(|d| d.key == key) {
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                if !d.dragging && p.distance(d.from) >= CHIP_DRAG_START {
                    d.dragging = true;
                }
                if d.dragging {
                    let g = gap_at(p);
                    d.gap = Some(g);
                    if let Some((r, _, _)) = rects.get(g.min(rects.len().saturating_sub(1))) {
                        let mx = if g < rects.len() {
                            r.left() - 2.0
                        } else {
                            r.right() + 1.0
                        };
                        ui.painter().line_segment(
                            [pos2(mx, r.top()), pos2(mx, r.bottom())],
                            Stroke::new(2.0, style::ACCENT),
                        );
                    }
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                if d.dragging {
                    drop = d.gap.map(|g| (d.range, g));
                }
                self.chip_drag = None;
            }
        }
        let move_to =
            |items: &mut Vec<Item>, s0: usize, s1: usize, gap: usize| -> Option<[usize; 2]> {
                if gap > items.len() || (gap >= s0 && gap <= s1 + 1) {
                    return None;
                }
                let block: Vec<Item> = items[s0..=s1].to_vec();
                let mut rest: Vec<Item> = items[..s0].to_vec();
                rest.extend_from_slice(&items[s1 + 1..]);
                let at = if gap > s1 { gap - block.len() } else { gap };
                let mut next = rest[..at].to_vec();
                next.extend(block.iter().cloned());
                next.extend_from_slice(&rest[at..]);
                *items = next;
                Some([at, at + block.len() - 1])
            };
        let remove_range = |items: &mut Vec<Item>, s: [usize; 2]| {
            let doomed: Vec<Item> = items[s[0]..=s[1]].to_vec();
            for t in doomed {
                if let Some(k) = items.iter().position(|x| *x == t) {
                    *items = e::remove_item(items, k);
                }
            }
        };
        if let Some((r, g)) = drop {
            if let Some(ns) = move_to(&mut items, r[0], r[1], g) {
                sel = Some(ns);
                out = Some(e::serialize(&items, ctx));
            }
        }
        if !ro {
            let del = box_keys.0.contains(&crate::ui::focus::Key::Delete);
            let left = move_keys.contains(&crate::ui::focus::Key::AltLeft);
            let right = move_keys.contains(&crate::ui::focus::Key::AltRight);
            if let (true, Some(s)) = (del, sel) {
                remove_range(&mut items, s);
                sel = None;
                out = Some(e::serialize(&items, ctx));
            } else if let (true, Some(s)) = (left || right, sel) {
                let gap = if left {
                    s[0].checked_sub(1)
                } else {
                    Some(s[1] + 2)
                };
                if let Some(ns) = gap.and_then(|g| move_to(&mut items, s[0], s[1], g)) {
                    sel = Some(ns);
                    out = Some(e::serialize(&items, ctx));
                    crate::ui::focus::focus_on(chip_id(ns[0]));
                }
            }
        }
        *y = top + chips_h + 6.0;
        if let (Some(s), false) = (sel, ro) {
            let one = (s[0] == s[1]).then(|| items[s[0]].clone());
            let plain = matches!(one, Some(Item::Text(_)));
            let initial = if plain {
                one.as_ref().map_or(String::new(), |i| i.value().to_owned())
            } else {
                e::serialize(&items[s[0]..=s[1]], ctx)
            };
            if self
                .selection_field
                .as_ref()
                .is_none_or(|(k, r, _)| k != key || *r != s)
            {
                self.selection_field = Some((key.to_owned(), s, initial));
            }
            let label = if plain { "Text" } else { "Format text" };
            ui.painter().text(
                pos2(x, *y + 14.0),
                Align2::LEFT_CENTER,
                label,
                font(12.0, Weight::Regular),
                style::DIM,
            );
            let fr = Rect::from_min_size(pos2(x + 82.0, *y), vec2(w - 82.0 - 90.0, 28.0));
            let fid = Id::unique(("hsv-edit", key));
            let (_, _, buf) = self.selection_field.as_mut().unwrap();
            let resp = field(ui, fr, buf, fid, true);
            widgets::probe(ui, || "hsv:editField".into(), fr, None);
            if std::mem::take(&mut self.focus_edit) {
                resp.request_focus();
            }
            if resp.changed() {
                let v = buf.clone();
                let parts = if plain {
                    if v.is_empty() {
                        Vec::new()
                    } else {
                        vec![Item::Text(v)]
                    }
                } else {
                    e::parse(&v, ctx)
                };
                let n = parts.len();
                let mut next = items[..s[0]].to_vec();
                next.extend(parts);
                next.extend_from_slice(&items[s[1] + 1..]);
                items = next;
                sel = (n > 0).then(|| [s[0], s[0] + n - 1]);
                if let (Some(ns), Some(b)) = (sel, self.selection_field.as_mut()) {
                    b.1 = ns;
                }
                out = Some(e::serialize(&items, ctx));
            }
            if button(
                ui,
                icons,
                fr.right() + 8.0,
                *y,
                None,
                "Remove",
                "removeParts",
                true,
            )
            .1
            {
                remove_range(&mut items, s);
                sel = None;
                out = Some(e::serialize(&items, ctx));
            }
            *y += 34.0;
        }
        if !ro {
            let mut insert: Option<Item> = None;
            let af = font(11.5, Weight::Regular);
            ui.painter().text(
                pos2(x, *y + 12.0),
                Align2::LEFT_CENTER,
                "Add",
                font(12.0, Weight::Regular),
                style::DIM,
            );
            let mut ax = x + 40.0;
            let mut adds: Vec<(String, Item, &str)> =
                vec![("text".into(), Item::Text("text".into()), "text")];
            for t in &allowed {
                if *t == "%" {
                    continue;
                }
                adds.push((
                    e::token(t).map_or(String::new(), |x| x.label.to_owned()),
                    Item::Token((*t).to_owned()),
                    t,
                ));
            }
            if !allowed.contains(&"n") {
                adds.push(("line break".into(), Item::Text("\n".into()), "br"));
            }
            for (label, item, id) in adds {
                let bw = text_width(ui, &label, &af) + 14.0;
                if ax + bw > x + w {
                    ax = x + 40.0;
                    *y += 26.0;
                }
                let r = Rect::from_min_size(pos2(ax, *y), vec2(bw, 22.0));
                let resp = ui.interact(r, Id::unique(("hsv-add", key, id)), Sense::CLICK);
                let tok = matches!(item, Item::Token(_));
                ui.painter().rect_filled(
                    r,
                    6.0,
                    if resp.hovered() {
                        rgba(255, 255, 255, 0.16)
                    } else if tok {
                        rgba(142, 84, 233, 0.22)
                    } else {
                        rgba(255, 255, 255, 0.07)
                    },
                );
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    &label,
                    af.clone(),
                    style::TEXT,
                );
                // Probe names unique without case (the proofs' readers may fold it).
                widgets::probe(
                    ui,
                    || {
                        if id.chars().any(|c| c.is_ascii_uppercase()) {
                            format!("hsv:add:{}-upper", id.to_lowercase())
                        } else {
                            format!("hsv:add:{id}")
                        }
                    },
                    r,
                    None,
                );
                if resp.clicked() {
                    insert = Some(item);
                }
                ax += bw + 4.0;
            }
            *y += 28.0;
            if let Some(it) = insert {
                let at = sel.map_or(items.len(), |s| s[1] + 1);
                let focus = matches!(&it, Item::Text(v) if v != "\n");
                items = e::insert_item(&items, at, it);
                sel = Some([at, at]);
                self.focus_edit = focus;
                self.selection_field = None;
                out = Some(e::serialize(&items, ctx));
            }
            let mut flow = Flow::new(x, x + w, *y, 6.0, 32.0);
            let at = flow.place(130.0);
            ui.painter().text(
                pos2(at.x, at.y + 13.0),
                Align2::LEFT_CENTER,
                "Style",
                font(12.0, Weight::Regular),
                style::DIM,
            );
            let range_of =
                |sel: Option<[usize; 2]>, n: usize| sel.unwrap_or([0, n.saturating_sub(1)]);
            let mut style: Option<(Style, StyleValue)> = None;
            let size_tag = sel.and_then(|s| {
                if s[0] != s[1] {
                    return None;
                }
                let Item::Tag(v) = &items[s[0]] else {
                    return None;
                };
                let t = e::tag_info(v);
                if t.name != "size" {
                    return None;
                }
                if t.close {
                    e::partner(&items, s[0])
                } else {
                    Some(s[0])
                }
            });
            let size_value = match size_tag {
                Some(k) => e::tag_info(items[k].value()).value,
                None if !items.is_empty() => e::size_at(&items, range_of(sel, items.len())[0]),
                None => None,
            };
            let mut options: Vec<String> = SIZES.iter().map(|v| format!("{v}%")).collect();
            options.push("no size".into());
            let current = size_value
                .as_ref()
                .and_then(|v| v.strip_suffix('%').and_then(|n| n.parse::<f64>().ok()))
                .and_then(|n| SIZES.iter().position(|s| f64::from(*s) == n));
            let shown_custom = size_value.is_some() && current.is_none();
            let sr = Rect::from_min_size(pos2(at.x + 44.0, at.y), vec2(86.0, 26.0));
            if shown_custom {
                options.push(size_value.clone().unwrap_or_default());
            }
            let cur_idx = if shown_custom {
                Some(options.len() - 1)
            } else {
                current
            };
            if let Some(k) = dropdown(
                &mut self.open_select,
                ui,
                sr,
                &format!("{key}:size"),
                &options,
                cur_idx,
                !items.is_empty(),
            ) {
                if k <= SIZES.len() {
                    let v = SIZES.get(k).copied();
                    match (size_tag, v) {
                        (Some(t), Some(v)) => {
                            items[t] = Item::Tag(format!("<size={v}%>"));
                            out = Some(e::serialize(&items, ctx));
                        }
                        (_, v) => {
                            style = Some((
                                Style::Size,
                                v.map_or(StyleValue::None, |v| StyleValue::Num(f64::from(v))),
                            ))
                        }
                    }
                }
            }
            let at = flow.place(124.0);
            let mut sx = at.x;
            for (name, label, title) in [
                (Style::Bold, "B", "Bold"),
                (Style::Italic, "I", "Italic"),
                (Style::Underline, "U", "Underline"),
                (Style::Strikethrough, "S", "Strikethrough"),
            ] {
                let r = Rect::from_min_size(pos2(sx, at.y), vec2(28.0, 26.0));
                let rg = range_of(sel, items.len());
                let wrapped = !items.is_empty() && e::wrapped_by(&items, rg[0], rg[1], name);
                let resp = ui
                    .interact(
                        r,
                        Id::unique(("hsv-style", key, name.tag_name())),
                        Sense::CLICK,
                    )
                    .on_hover_text(title);
                ui.painter().rect_filled(
                    r,
                    6.0,
                    if wrapped {
                        style::ACCENT_SOFT
                    } else if resp.hovered() {
                        rgba(255, 255, 255, 0.14)
                    } else {
                        rgba(255, 255, 255, 0.07)
                    },
                );
                let wgt = if name == Style::Bold {
                    Weight::Bold
                } else {
                    Weight::Regular
                };
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    font(13.0, wgt),
                    style::TEXT,
                );
                widgets::probe(
                    ui,
                    || format!("hsv:style:{}", name.tag_name()),
                    r,
                    Some(wrapped),
                );
                if resp.clicked() {
                    style = Some((
                        name,
                        if wrapped {
                            StyleValue::None
                        } else {
                            StyleValue::On
                        },
                    ));
                }
                sx += 32.0;
            }
            let at = flow.place(40.0);
            let cr = Rect::from_min_size(pos2(at.x, at.y + 1.0), vec2(40.0, 24.0));
            let mut rgb = [255u8; 3];
            let picked = widgets::colour_input(ui, cr, &mut rgb);
            widgets::probe(ui, || "hsv:style:color".into(), cr, None);
            if picked {
                style = Some((
                    Style::Color,
                    StyleValue::Str(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])),
                ));
            }
            let nw = text_width(ui, "no color", &font(12.0, Weight::Regular)) + 16.0;
            let at = flow.place(nw);
            let nr = Rect::from_min_size(at, vec2(nw, 26.0));
            if widgets::activated(&pill(
                ui,
                nr,
                Id::unique(("hsv-nocolor", key)),
                "no color",
                false,
                12.0,
            )) {
                style = Some((Style::Color, StyleValue::None));
            }
            *y = flow.y + 32.0;
            if let (Some((name, value)), false) = (style, items.is_empty()) {
                let s = range_of(sel, items.len());
                let before = items.len();
                items = e::apply_style(&items, s[0], s[1], name, &value);
                let shift = (items.len() as isize - before as isize).signum();
                let ns = [
                    (s[0] as isize + shift).max(0) as usize,
                    (s[1] as isize + shift).max(0) as usize,
                ];
                sel = Some([
                    ns[0].min(items.len().saturating_sub(1)),
                    ns[1].min(items.len().saturating_sub(1)),
                ]);
                out = Some(e::serialize(&items, ctx));
            }
        }
        let pr = Rect::from_min_size(pos2(x, *y), vec2(w.min(320.0), 76.0));
        let shown = out.clone().unwrap_or_else(|| text.to_owned());
        let ctx2 = ui.ctx().clone();
        if let Some(p) = self.preview(&ctx2) {
            preview(p, ui.painter(), pr, &shown);
        }
        ui.painter()
            .rect_stroke(pr, 6.0, Stroke::new(1.0, style::BORDER), StrokeKind::Inside);
        widgets::probe(ui, || format!("hsv:textPreview:{key}"), pr, None);
        *y = pr.bottom() + 2.0;
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            caption,
            font(11.0, Weight::Regular),
            style::FAINT,
        );
        *y += 16.0;
        match sel {
            Some(s) => {
                self.chip_selections.insert(key.to_owned(), (s, shown));
            }
            None => {
                self.chip_selections.remove(key);
            }
        }
        out.filter(|t| t != text)
    }

    pub(super) fn chain_link(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        italics: bool,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        let json = wk.json.clone();
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            "Chain links",
            font(13.0, Weight::Semibold),
            style::TEXT,
        );
        *y += 18.0;
        *y += hint(
            ui,
            pos2(x, *y),
            w,
            "Every link after a chain’s head (always 20 points)",
            style::FAINT,
        ) + 6.0;
        let d = json
            .get("chainLinkDisplay")
            .filter(|d| matches!(d, Json::Obj(_)))
            .cloned();
        let Some(d) = d else {
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                "Not set: HitScoreVisualizer shows an underlined 20 in white.",
                style::FAINT,
            ) + 4.0;
            if !ro && button(ui, icons, x, *y, None, "Set the link text", "setLink", true).1 {
                if let Some(wk) = &mut self.work {
                    set(
                        &mut wk.json,
                        "chainLinkDisplay",
                        Json::Obj(vec![
                            ("text".into(), Json::str("%s")),
                            ("color".into(), Json::Arr(vec![Json::Num(1.0); 4])),
                        ]),
                    );
                    *changed = true;
                }
            }
            *y += 40.0;
            return;
        };
        let mut rgb = rgb_bytes(hsv::read_color(d.get("color")));
        ui.painter().text(
            pos2(x, *y + 14.0),
            Align2::LEFT_CENTER,
            "Color",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let cr = Rect::from_min_size(pos2(x + 50.0, *y + 2.0), vec2(40.0, 24.0));
        if !ro && widgets::colour_input(ui, cr, &mut rgb) {
            if let Some(wk) = &mut self.work {
                if let Some(d) = child_mut(&mut wk.json, "chainLinkDisplay") {
                    write_color(d, rgb);
                }
                *changed = true;
            }
        }
        let mut flow = Flow::new(x, x + w, *y, 14.0, 30.0);
        let _ = flow.place(90.0);
        let at = flow.place(152.0 + text_width(ui, "100%", &font(11.0, Weight::Regular)));
        self.opacity(
            ui,
            at,
            "chainLinkDisplay",
            0,
            Some("chainLinkDisplay"),
            &text_of(&d),
            ro,
            changed,
        );
        *y = flow.y + 34.0;
        let json2 = json.clone();
        let d2 = d.clone();
        let preview = move |p: &Preview, painter: &egui::Painter, r: Rect, text: &str| {
            let mut j = json2.clone();
            let mut dd = d2.clone();
            set(&mut dd, "text", Json::str(text));
            set(&mut j, "chainLinkDisplay", dd);
            if let Some(c) = hsv::load_config(&j).config {
                let (t, color) = hsv::judge(
                    &c,
                    &e::sample_details(0.0, 0.0, 0.0, Gameplay::ChainLink, 0.12),
                );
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
        };
        let ctx = e::token_set_for(&json);
        if let Some(t) = self.text_builder(
            ui,
            icons,
            y,
            x,
            w,
            "chainLink",
            &text_of(&d),
            ctx,
            "Its text",
            ro,
            &preview,
        ) {
            if let Some(wk) = &mut self.work {
                if let Some(d) = child_mut(&mut wk.json, "chainLinkDisplay") {
                    set(d, "text", Json::Str(t));
                }
                *changed = true;
            }
        }
        if !ro
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                "Use HitScoreVisualizer’s",
                "unsetLink",
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                remove(&mut wk.json, "chainLinkDisplay");
                *changed = true;
            }
        }
        *y += 40.0;
    }
}
