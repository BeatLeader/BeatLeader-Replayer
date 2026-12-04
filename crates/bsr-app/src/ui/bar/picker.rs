use egui::{pos2, vec2, Align2, Id, Rect, Sense, Stroke, StrokeKind};

use crate::ui::difficulty::{difficulty_color, difficulty_name};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{ellipsize, glass, text_width};
use crate::ui::{Action, Ui, View};

impl Ui {
    pub(in crate::ui) fn picker(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let w = 360f32.min(screen.width() - 16.0);
        let tf = font(13.0, Weight::Semibold);
        let df = font(12.0, Weight::Semibold);
        let mut rows: Vec<(String, Vec<(String, String, Option<String>, bool)>)> = Vec::new();
        for set in &view.sets {
            let ds = set
                .difficulties
                .iter()
                .map(|d| {
                    let on = view.pick.as_ref().is_some_and(|p| {
                        p.characteristic == set.characteristic && p.difficulty == d.difficulty
                    });
                    (
                        d.difficulty.clone(),
                        difficulty_name(&d.difficulty),
                        d.label.clone(),
                        on,
                    )
                })
                .collect();
            rows.push((set.characteristic.clone(), ds));
        }
        let mut h = 10.0 + 20.0 + 6.0;
        let mut placed = Vec::new();
        let mut headers = Vec::with_capacity(rows.len());
        for (ci, (_, ds)) in rows.iter().enumerate() {
            h += if ci > 0 { 8.0 } else { 0.0 };
            headers.push(h);
            h += 16.0 + 4.0;
            let mut x = 12.0;
            let mut line_h = 0.0f32;
            for (di, (_, name, label, _)) in ds.iter().enumerate() {
                let bw = text_width(ui, name, &df).max(label.as_deref().map_or(0.0, |l| {
                    text_width(ui, l, &font(10.0, Weight::Regular)).min(140.0)
                })) + 20.0
                    + 2.0;
                let bh = if label.is_some() { 40.0 } else { 28.0 };
                if x + bw > w - 12.0 && x > 12.0 {
                    x = 12.0;
                    h += line_h + 6.0;
                    line_h = 0.0;
                }
                placed.push((ci, di, x, h, bw, bh));
                x += bw + 6.0;
                line_h = line_h.max(bh);
            }
            h += line_h;
        }
        h += 12.0;
        let bar_top = screen.bottom() - style::BAR_H;
        let rect = Rect::from_min_size(
            pos2(
                (screen.left() + style::GUTTER + 100.0)
                    .min(screen.right() - w - 8.0)
                    .max(8.0),
                bar_top - 8.0 - h,
            ),
            vec2(w, h),
        );
        self.places.picker.push(rect);
        egui::Area::new(Id::unique("picker"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, style::RADIUS_S, style::PANEL);
                let title = ui.painter().text(
                    rect.min + vec2(12.0, 10.0),
                    Align2::LEFT_TOP,
                    "Difficulty",
                    tf.clone(),
                    style::TEXT,
                );
                if let Some(p) = view.pick.as_ref().filter(|p| !p.requested) {
                    ui.painter().text(
                        pos2(title.right() + 4.0, title.bottom()),
                        Align2::LEFT_BOTTOM,
                        format!("(the hardest of {})", p.characteristic),
                        font(11.0, Weight::Regular),
                        style::DIM,
                    );
                }
                for (ci, (ch, _)) in rows.iter().enumerate() {
                    ui.painter().text(
                        rect.min + vec2(12.0, headers[ci]),
                        Align2::LEFT_TOP,
                        ch.to_uppercase(),
                        font(11.0, Weight::Regular),
                        style::DIM,
                    );
                    for &(_, di, x, yy, bw, bh) in placed.iter().filter(|p| p.0 == ci) {
                        let (diff, name, label, on) = &rows[ci].1[di];
                        let br = Rect::from_min_size(rect.min + vec2(x, yy), vec2(bw, bh));
                        let color = difficulty_color(diff);
                        let resp =
                            ui.interact(br, Id::unique("pick").with(ci).with(di), Sense::CLICK);
                        let fill = if *on {
                            color
                        } else {
                            color.gamma_multiply(if resp.hovered() { 0.32 } else { 0.18 })
                        };
                        ui.painter().rect_filled(br, 8.0, fill);
                        ui.painter().rect_stroke(
                            br,
                            8.0,
                            Stroke::new(1.0, color.gamma_multiply(0.7)),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            br.left_top() + vec2(10.0, 5.0),
                            Align2::LEFT_TOP,
                            name,
                            df.clone(),
                            style::TEXT,
                        );
                        if let Some(l) = label {
                            let lf = font(10.0, Weight::Regular);
                            ui.painter().text(
                                br.left_top() + vec2(10.0, 22.0),
                                Align2::LEFT_TOP,
                                ellipsize(ui, l, &lf, 140.0),
                                lf,
                                style::DIM,
                            );
                        }
                        if resp.clicked() {
                            self.picker_open = false;
                            if !*on {
                                actions.push(Action::Difficulty {
                                    mode: rows[ci].0.clone(),
                                    difficulty: diff.clone(),
                                });
                            }
                        }
                    }
                }
            });
    }
}
