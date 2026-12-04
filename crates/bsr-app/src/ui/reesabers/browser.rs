use std::time::Instant;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_reesabers as rs;
use egui::{pos2, vec2, Align2, Id, Rect, Stroke, StrokeKind};

use super::controls::{icon_button, icon_button_turned, link};
use super::{ReeUi, ERROR, SEARCH_DELAY};
use crate::app::reesabers::{Browse, CardView, PresetSort, ReeAction, ReeView, PAGE_SIZE};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, dropdown, hint, pill, text_width};
use crate::ui::Action;

impl ReeUi {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn browser(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        actions: &mut Vec<Action>,
    ) {
        let b = &v.browse;
        if v.cards.is_none() && !v.browse_loading {
            actions.push(Action::Ree(ReeAction::Browse(b.clone())));
        }
        if let Some(t) = self.add_target_list {
            let text = format!("Adding to: {}. ", rs::list_of(t).map_or("", |l| l.name));
            ui.painter().text(
                pos2(x, *y + 8.0),
                Align2::LEFT_CENTER,
                &text,
                font(11.5, Weight::Regular),
                style::FAINT,
            );
            let tw = text_width(ui, &text, &font(11.5, Weight::Regular));
            if link(ui, pos2(x + tw, *y), "Any list", "anyList").1 {
                self.add_target_list = None;
                actions.push(Action::Ree(ReeAction::Browse(Browse {
                    parts: 0,
                    page: 1,
                    ..b.clone()
                })));
            }
            *y += 22.0;
        }
        let order_w = 28.0;
        let sort_w = 120.0;
        let sr = Rect::from_min_size(pos2(x, *y), vec2(w - sort_w - order_w - 12.0, 28.0));
        let te = egui::TextEdit::singleline(&mut self.search)
            .id(Id::unique("ree-search"))
            .font(font(13.0, Weight::Regular))
            .hint_text("Search presets or authors")
            .margin(vec2(6.0, 4.0));
        let resp = ui.put(sr, te);
        widgets::probe(ui, || "ree:search".into(), sr, None);
        if resp.changed() {
            self.search_typed_at = Some(Instant::now() + SEARCH_DELAY);
        }
        if let Some(at) = self.search_typed_at {
            if Instant::now() >= at {
                self.search_typed_at = None;
                actions.push(Action::Ree(ReeAction::Browse(Browse {
                    search: self.search.clone(),
                    page: 1,
                    ..b.clone()
                })));
            } else {
                ui.ctx().request_repaint_after(at - Instant::now());
            }
        }
        let names: Vec<String> = PresetSort::ALL
            .iter()
            .map(|s| s.label().to_owned())
            .collect();
        let cur = PresetSort::ALL
            .iter()
            .position(|s| *s == b.sort)
            .unwrap_or(0);
        let dr = Rect::from_min_size(pos2(sr.right() + 6.0, *y + 1.0), vec2(sort_w, 26.0));
        if let Some(k) = dropdown(open, ui, dr, "ree:sort", &names, Some(cur), true) {
            actions.push(Action::Ree(ReeAction::Browse(Browse {
                sort: PresetSort::ALL[k],
                page: 1,
                ..b.clone()
            })));
        }
        let or = Rect::from_min_size(pos2(dr.right() + 6.0, *y), vec2(order_w, 28.0));
        let tip = if b.desc {
            "Descending (click for ascending)"
        } else {
            "Ascending (click for descending)"
        };
        let turn = if b.desc { std::f32::consts::PI } else { 0.0 };
        if icon_button_turned(ui, icons, or, Icon::ArrowUp, tip, "order", true, turn) {
            actions.push(Action::Ree(ReeAction::Browse(Browse {
                desc: !b.desc,
                page: 1,
                ..b.clone()
            })));
        }
        *y += 36.0;
        for (chips, parts) in [
            (rs::parts().collect::<Vec<_>>(), true),
            (rs::TAGS.to_vec(), false),
        ] {
            let mask = if parts { b.parts } else { b.tags };
            let cf = font(11.5, Weight::Semibold);
            let mut cx = x;
            for (bit, name) in chips {
                let cw = text_width(ui, name, &cf) + 18.0;
                if cx + cw > x + w {
                    cx = x;
                    *y += 28.0;
                }
                let r = Rect::from_min_size(pos2(cx, *y), vec2(cw, 24.0));
                let on = mask & bit != 0;
                let resp = pill(ui, r, Id::unique(("ree-chip", parts, bit)), name, on, 11.5);
                widgets::probe(ui, || format!("ree:chip:{name}"), r, Some(on));
                if widgets::activated(&resp) {
                    let m = mask ^ bit;
                    actions.push(Action::Ree(ReeAction::Browse(if parts {
                        Browse {
                            parts: m,
                            page: 1,
                            ..b.clone()
                        }
                    } else {
                        Browse {
                            tags: m,
                            page: 1,
                            ..b.clone()
                        }
                    })));
                }
                cx += cw + 6.0;
            }
            *y += 32.0;
        }
        if !v.browse_error.is_empty() {
            *y += hint(ui, pos2(x, *y), w, &v.browse_error, ERROR) + 6.0;
        }
        let Some(cards) = &v.cards else {
            *y += hint(ui, pos2(x, *y), w, "Loading presets...", style::FAINT) + 6.0;
            return;
        };
        if cards.is_empty() && v.browse_error.is_empty() {
            *y += hint(ui, pos2(x, *y), w, "No preset matches.", style::FAINT) + 6.0;
        }
        let cols = if ui.ctx().content_rect().width() <= 520.0 {
            1
        } else {
            2
        };
        let cw = (w - CARD_GAP * (cols - 1) as f32) / cols as f32;
        let loading = v.browse_loading;
        *y += 6.0;
        ui.scope(|ui| {
            if loading {
                ui.multiply_opacity(0.5);
            }
            for row in cards.chunks(cols) {
                let laid: Vec<CardLayout> =
                    row.iter().map(|c| self.card_layout(ui, c, cw)).collect();
                let h = laid.iter().map(|l| l.height).fold(0.0, f32::max);
                for (k, (card, l)) in row.iter().zip(laid).enumerate() {
                    let r =
                        Rect::from_min_size(pos2(x + k as f32 * (cw + CARD_GAP), *y), vec2(cw, h));
                    self.card(ui, icons, r, v, card, l, !loading, actions);
                }
                if std::mem::take(&mut self.scroll_to_cards) {
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                        Some(egui::Align::TOP),
                    );
                }
                *y += h + CARD_GAP;
            }
        });
        let pages = v.total.div_ceil(PAGE_SIZE).max(1);
        let label = format!("Page {} of {pages}", b.page);
        let lf = font(12.0, Weight::Regular);
        let lw = text_width(ui, &label, &lf);
        let left = x + (w - (32.0 + 8.0 + lw + 8.0 + 32.0)) / 2.0;
        let pr = Rect::from_min_size(pos2(left, *y), vec2(32.0, 32.0));
        if icon_button(
            ui,
            icons,
            pr,
            Icon::ArrowLeft,
            "Previous page",
            "prev",
            b.page > 1,
        ) {
            actions.push(Action::Ree(ReeAction::Browse(Browse {
                page: b.page - 1,
                ..b.clone()
            })));
        }
        ui.painter().text(
            pos2(pr.right() + 8.0, pr.center().y),
            Align2::LEFT_CENTER,
            &label,
            lf,
            style::DIM,
        );
        let nr = Rect::from_min_size(pos2(pr.right() + 16.0 + lw, *y), vec2(32.0, 32.0));
        if icon_button(
            ui,
            icons,
            nr,
            Icon::ArrowRight,
            "Next page",
            "next",
            b.page < pages,
        ) {
            actions.push(Action::Ree(ReeAction::Browse(Browse {
                page: b.page + 1,
                ..b.clone()
            })));
        }
        *y += 40.0;
    }

    fn card_layout<'c>(&self, ui: &egui::Ui, card: &'c CardView, cw: f32) -> CardLayout<'c> {
        let mut rows = Vec::new();
        let mut height = cw * 9.0 / 16.0 + CARD_PAD_TOP + NAME_H + 3.0 + SUB_H + CARD_PAD_BOTTOM;
        for f in card.files.iter().filter(|f| {
            self.add_target_list.is_none_or(|t| {
                card.record.as_ref().is_some_and(|r| {
                    rs::files_for(r, t)
                        .iter()
                        .any(|x| x.get("id") == Some(&Json::Num(f.id)))
                })
            })
        }) {
            let cat = f
                .root_type
                .and_then(|t| rs::category_of_root(Some(&Json::Num(f64::from(t)))));
            let mut buttons: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
            if let Some(c) = cat {
                if let Some(t) = self.add_target_list {
                    buttons.push(("Add", vec![t]));
                } else if c.lists.len() == 2 {
                    buttons.push(("Left", vec![c.lists[0]]));
                    buttons.push(("Right", vec![c.lists[1]]));
                    buttons.push(("Both", c.lists.to_vec()));
                } else {
                    buttons.push(("Add", c.lists.to_vec()));
                }
            }
            let kind = match (cat, f.root_type) {
                (Some(_), Some(t)) => rs::ROOT_NAMES.get(t as usize).copied(),
                _ => None,
            };
            let width = cw - 16.0;
            let badge_w = |t: &str| text_width(ui, t, &font(10.5, Weight::Semibold)) + 14.0;
            let group_w: f32 = if kind.is_none() {
                badge_w("unknown kind")
            } else {
                buttons
                    .iter()
                    .map(|(l, _)| text_width(ui, l, &font(11.5, Weight::Regular)) + 16.0 + 3.0)
                    .sum::<f32>()
                    - 3.0
            };
            let mut used = text_width(ui, &f.name, &font(11.5, Weight::Regular)).min(width);
            let mut line = 0;
            let badge_line = kind.map(|k| {
                let bw = badge_w(k);
                if used + 4.0 + bw > width {
                    line += 1;
                    used = bw;
                } else {
                    used += 4.0 + bw;
                }
                line
            });
            if used + 4.0 + group_w > width {
                line += 1;
            }
            let group_line = line;
            height += 3.0 + 4.0 + (line + 1) as f32 * FILE_LINE + line as f32 * 4.0;
            rows.push(FileRow {
                file: f,
                buttons,
                kind,
                badge_line,
                group_line,
                group_w,
            });
        }
        CardLayout { rows, height }
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        r: Rect,
        v: &ReeView,
        card: &CardView,
        l: CardLayout<'_>,
        live: bool,
        actions: &mut Vec<Action>,
    ) {
        let radius = 12u8;
        ui.painter()
            .rect_filled(r, radius, rgba(255, 255, 255, 0.05));
        let cover = Rect::from_min_size(r.min, vec2(r.width(), r.width() * 9.0 / 16.0));
        self.paint_cover(
            ui,
            icons,
            cover,
            egui::CornerRadius {
                nw: radius,
                ne: radius,
                sw: 0,
                se: 0,
            },
            22.0,
            card.cover.as_ref(),
        );
        ui.painter().rect_stroke(
            r,
            radius,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        widgets::probe(ui, || format!("ree:card:{}", js_number(card.id)), r, None);
        let (x, w) = (r.left() + 8.0, r.width() - 16.0);
        let mut cy = cover.bottom() + CARD_PAD_TOP;
        let nf = font(12.5, Weight::Semibold);
        ui.painter().text(
            pos2(x, cy + NAME_H / 2.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &card.name, &nf, w),
            nf,
            style::TEXT,
        );
        cy += NAME_H + 3.0;
        let parts: Vec<&str> = rs::parts()
            .filter(|(bit, _)| card.parts & bit != 0)
            .map(|(_, n)| n)
            .collect();
        let sub = [
            if card.owner.is_empty() {
                String::new()
            } else {
                format!("by {}", card.owner)
            },
            parts.join(", "),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let sf = font(11.0, Weight::Regular);
        ui.painter().text(
            pos2(x, cy + SUB_H / 2.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &sub, &sf, w),
            sf,
            style::FAINT,
        );
        cy += SUB_H;
        let ff = font(11.5, Weight::Regular);
        let kf = font(10.5, Weight::Semibold);
        let badge = |ui: &egui::Ui, at: egui::Pos2, text: &str| -> f32 {
            let bw = text_width(ui, text, &kf) + 14.0;
            let br = Rect::from_min_size(at, vec2(bw, 16.0));
            ui.painter().rect_filled(br, 8.0, rgba(255, 255, 255, 0.08));
            ui.painter().text(
                br.center(),
                Align2::CENTER_CENTER,
                text,
                kf.clone(),
                style::FAINT,
            );
            bw
        };
        for row in l.rows {
            cy += 3.0;
            ui.painter().hline(
                r.left() + 8.0..=r.right() - 8.0,
                cy + 0.5,
                Stroke::new(1.0, style::BORDER),
            );
            cy += 4.0;
            let line_y = |k: usize| cy + k as f32 * (FILE_LINE + 4.0);
            let right = r.right() - 8.0;
            let buttons_y = line_y(row.group_line);
            let group_left = right - row.group_w;
            let mut bx = right;
            if row.kind.is_none() {
                bx -= row.group_w;
                badge(
                    ui,
                    pos2(bx, buttons_y + (FILE_LINE - 16.0) / 2.0),
                    "unknown kind",
                );
            }
            for (label, lists) in row.buttons.into_iter().rev() {
                let bw = text_width(ui, label, &ff) + 16.0;
                bx -= bw;
                let br = Rect::from_min_size(pos2(bx, buttons_y), vec2(bw, FILE_LINE));
                bx -= 3.0;
                let full = lists.iter().any(|k| v.mine.list(k).len() >= rs::MAX_GROUPS);
                let names: Vec<&str> = lists
                    .iter()
                    .filter_map(|k| rs::list_of(k))
                    .map(|l| l.name)
                    .collect();
                let resp = pill(
                    ui,
                    br,
                    Id::unique((
                        "ree-add-file",
                        js_number(card.id),
                        js_number(row.file.id),
                        label,
                    )),
                    label,
                    false,
                    11.5,
                )
                .on_hover_text(if full {
                    format!("At most {} groups per list", rs::MAX_GROUPS)
                } else {
                    format!("Add to {}", names.join(" and "))
                });
                widgets::probe(
                    ui,
                    || format!("ree:addFile:{}:{label}", js_number(row.file.id)),
                    br,
                    Some(!full),
                );
                if full {
                    ui.painter()
                        .rect_filled(br, FILE_LINE / 2.0, rgba(16, 16, 24, 0.6));
                } else if live && widgets::activated(&resp) {
                    if let Some(record) = card.record.clone() {
                        actions.push(Action::Ree(ReeAction::Add {
                            record,
                            cover: card.cover.as_ref().map(|c| c.0.clone()),
                            file_id: row.file.id,
                            lists: lists.clone(),
                        }));
                        if self.add_target_list.is_some() {
                            self.browsing = false;
                            self.add_target_list = None;
                        }
                    }
                }
            }
            let mut name_right = if row.group_line == 0 {
                group_left - 4.0
            } else {
                right
            };
            if let (Some(k), Some(bl)) = (row.kind, row.badge_line) {
                let bw = text_width(ui, k, &kf) + 14.0;
                let bx = if bl > 0 { x } else { name_right - bw };
                badge(ui, pos2(bx, line_y(bl) + (FILE_LINE - 16.0) / 2.0), k);
                if bl == 0 {
                    name_right = bx - 4.0;
                }
            }
            let name = widgets::ellipsize(ui, &row.file.name, &ff, (name_right - x).max(20.0));
            ui.painter().text(
                pos2(x, line_y(0) + FILE_LINE / 2.0),
                Align2::LEFT_CENTER,
                &name,
                ff.clone(),
                style::DIM,
            );
            cy = buttons_y + FILE_LINE;
        }
    }
}

const CARD_GAP: f32 = 8.0;
const CARD_PAD_TOP: f32 = 6.0;
const CARD_PAD_BOTTOM: f32 = 8.0;
const NAME_H: f32 = 16.0;
const SUB_H: f32 = 14.0;
const FILE_LINE: f32 = 22.0;

pub(super) struct FileRow<'c> {
    file: &'c crate::app::reesabers::FileView,
    buttons: Vec<(&'static str, Vec<&'static str>)>,
    kind: Option<&'static str>,
    badge_line: Option<usize>,
    group_line: usize,
    group_w: f32,
}

pub(super) struct CardLayout<'c> {
    rows: Vec<FileRow<'c>>,
    height: f32,
}
