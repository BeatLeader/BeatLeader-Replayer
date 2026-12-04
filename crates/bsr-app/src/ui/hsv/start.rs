use bsr_shell_hud::hsvedit as e;
use egui::{pos2, vec2, Align2, Id, Rect, Sense, Stroke, StrokeKind};

use super::controls::{button, field, h4};
use super::{ConfigEntry, HsvUi, DEFAULT_NEW_NAME, NAME_MAX_CHARS};
use crate::ui::icons::Icons;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets;
use crate::ui::Action;

impl HsvUi {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_dialog(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        current: Option<&ConfigEntry>,
        actions: &mut Vec<Action>,
    ) {
        let cur = current.and_then(|c| {
            (c.kind == "hsv")
                .then_some(())
                .and(c.json.as_ref())
                .map(|j| (c.name.as_str(), j))
        });
        let points = e::start_points(cur);
        if !points.iter().any(|p| p.id == self.new_pick) {
            self.new_pick = points[0].id.to_owned();
        }
        let top = *y;
        *y += 8.0;
        *y += h4(ui, pos2(x + 10.0, *y), "A new config");
        ui.painter().text(
            pos2(x + 10.0, *y + 14.0),
            Align2::LEFT_CENTER,
            "Name",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let fr = Rect::from_min_size(pos2(x + 80.0, *y), vec2(w - 90.0, 28.0));
        let resp = field(ui, fr, &mut self.new_name, Id::unique("hsv-new-name"), true);
        widgets::probe(ui, || "hsv:newName".into(), fr, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        *y += 36.0;
        ui.painter().text(
            pos2(x + 10.0, *y),
            Align2::LEFT_TOP,
            "Start from",
            font(12.0, Weight::Regular),
            style::DIM,
        );
        *y += 20.0;
        let cards: Vec<(String, &str, &str, bool)> = points
            .iter()
            .map(|p| {
                (
                    format!("start:{}", p.id),
                    p.name.as_str(),
                    p.note,
                    p.id == self.new_pick,
                )
            })
            .collect();
        if let (Some(k), _) = self.mode_grid(ui, x + 10.0, y, w - 20.0, &cards, false, true) {
            self.new_pick = points[k].id.to_owned();
        }
        *y += 4.0;
        let (cr, create) = button(ui, icons, x + 10.0, *y, None, "Create", "create", true);
        if create || enter {
            let p = points
                .iter()
                .find(|p| p.id == self.new_pick)
                .unwrap_or(&points[0]);
            let n: String = self.new_name.trim().chars().take(NAME_MAX_CHARS).collect();
            let n = if n.is_empty() {
                DEFAULT_NEW_NAME.to_owned()
            } else {
                n
            };
            self.creating = false;
            actions.push(Action::HsvAdd {
                name: n.clone(),
                json: p.json.clone(),
                message: Some(format!("Created \"{n}\" from {}.", p.name)),
            });
        }
        if button(
            ui,
            icons,
            cr.right() + 6.0,
            *y,
            None,
            "Cancel",
            "createCancel",
            true,
        )
        .1
        {
            self.creating = false;
        }
        *y += 40.0;
        ui.painter().rect_stroke(
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y - 4.0)),
            10.0,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        *y += 8.0;
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn mode_grid(
        &self,
        ui: &egui::Ui,
        x: f32,
        y: &mut f32,
        w: f32,
        cards: &[(String, &str, &str, bool)],
        preview: bool,
        enabled: bool,
    ) -> (Option<usize>, Vec<Rect>) {
        const MIN_W: f32 = 118.0;
        const GAP: f32 = 5.0;
        const PAD: f32 = 6.0;
        let cols = (((w + GAP) / (MIN_W + GAP)).floor() as usize).clamp(1, cards.len().max(1));
        let cw = (w - GAP * (cols as f32 - 1.0)) / cols as f32;
        let inner = (cw - 2.0 * PAD).max(10.0);
        let ph = if preview {
            (inner * 44.0 / 112.0).round()
        } else {
            0.0
        };
        let galleys: Vec<_> = cards
            .iter()
            .map(|(_, name, desc, _)| {
                (
                    ui.painter().layout(
                        name.to_string(),
                        font(12.0, Weight::Semibold),
                        style::TEXT,
                        inner,
                    ),
                    ui.painter().layout(
                        desc.to_string(),
                        font(10.5, Weight::Regular),
                        style::FAINT,
                        inner,
                    ),
                )
            })
            .collect();
        let mut clicked = None;
        let mut previews = Vec::with_capacity(cards.len());
        let mut top = *y;
        for (row, chunk) in galleys.chunks(cols).enumerate() {
            let h = chunk
                .iter()
                .map(|(n, d)| {
                    PAD + if preview { ph + 3.0 } else { 0.0 } + n.size().y + 3.0 + d.size().y + PAD
                })
                .fold(0.0, f32::max);
            for (c, (n, d)) in chunk.iter().enumerate() {
                let k = row * cols + c;
                let (id, _, _, on) = &cards[k];
                let r = Rect::from_min_size(pos2(x + c as f32 * (cw + GAP), top), vec2(cw, h));
                let resp = ui.interact(r, Id::unique(("hsv-card", id.as_str())), Sense::CLICK);
                ui.painter().rect_filled(
                    r,
                    10.0,
                    if *on {
                        style::ACCENT_SOFT
                    } else if resp.hovered() && enabled {
                        rgba(255, 255, 255, 0.08)
                    } else {
                        rgba(255, 255, 255, 0.04)
                    },
                );
                ui.painter().rect_stroke(
                    r,
                    10.0,
                    Stroke::new(
                        1.0,
                        if *on {
                            rgba(232, 49, 125, 0.6)
                        } else {
                            style::BORDER
                        },
                    ),
                    StrokeKind::Inside,
                );
                let mut ty = r.top() + PAD;
                if preview {
                    previews.push(Rect::from_min_size(
                        pos2(r.left() + PAD, ty),
                        vec2(inner, ph),
                    ));
                    ty += ph + 3.0;
                }
                ui.painter()
                    .galley(pos2(r.left() + PAD, ty), n.clone(), style::TEXT);
                ty += n.size().y + 3.0;
                ui.painter()
                    .galley(pos2(r.left() + PAD, ty), d.clone(), style::FAINT);
                widgets::probe(ui, || format!("hsv:card:{id}"), r, Some(*on));
                if enabled && resp.clicked() {
                    clicked = Some(k);
                }
            }
            top += h + GAP;
        }
        *y = top;
        (clicked, previews)
    }
}
