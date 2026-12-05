use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke};

use crate::ui::difficulty::{difficulty_color, difficulty_name};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, text_width};
use crate::ui::{Ui, View};

impl Ui {
    pub(super) fn chips(
        &mut self,
        ui: &mut egui::Ui,
        at: egui::Pos2,
        room: f32,
        view: &View,
    ) -> f32 {
        let Some(song) = &view.song else { return at.x };
        let mut x = at.x;
        let sw = ui.ctx().content_rect().width();
        let chip_max: f32 = if sw <= 400.0 {
            100.0
        } else if sw <= 520.0 {
            130.0
        } else if sw <= 760.0 {
            200.0
        } else {
            280.0
        };
        let chip = |ui: &mut egui::Ui,
                    x: f32,
                    max_w: f32,
                    id: &str,
                    title: &str,
                    sub: &str,
                    badge: Option<(&str, Color32)>,
                    flag: Option<egui::TextureId>|
         -> (Rect, egui::Response) {
            let tf = font(13.0, Weight::Semibold);
            let sf = font(11.0, Weight::Regular);
            let badge_w = badge.map_or(0.0, |(b, _)| {
                text_width(ui, b, &font(10.0, Weight::Semibold)) + 10.0 + 5.0
            }) + if flag.is_some() { 20.0 } else { 0.0 };
            let text_w = text_width(ui, title, &tf).max(badge_w + text_width(ui, sub, &sf));
            let w = (6.0 + 32.0 + 8.0 + text_w + 10.0).min(max_w).min(chip_max);
            let rect = Rect::from_min_size(pos2(x, at.y - 22.0), vec2(w, 44.0));
            let r = ui.interact(rect, Id::unique(id), Sense::CLICK);
            ui.painter().rect_filled(
                rect,
                12.0,
                if r.hovered() {
                    rgba(255, 255, 255, 0.12)
                } else {
                    rgba(255, 255, 255, 0.05)
                },
            );
            let tx = rect.left() + 6.0 + 32.0 + 8.0;
            let avail = rect.right() - 10.0 - tx;
            ui.painter().text(
                pos2(tx, at.y - 1.0),
                Align2::LEFT_BOTTOM,
                ellipsize(ui, title, &tf, avail),
                tf,
                style::TEXT,
            );
            let mut sx = tx;
            if let Some((b, c)) = badge {
                let bf = font(10.0, Weight::Semibold);
                let bw = text_width(ui, b, &bf) + 10.0;
                let br = Rect::from_min_size(pos2(sx, at.y + 1.0), vec2(bw, 15.0));
                ui.painter().rect_filled(br, 4.0, c);
                ui.painter()
                    .text(br.center(), Align2::CENTER_CENTER, b, bf, Color32::WHITE);
                sx = br.right() + 5.0;
            }
            if let Some(f) = flag {
                let fr = Rect::from_min_size(pos2(sx, at.y + 3.0), vec2(16.0, 11.0));
                ui.painter().add(
                    egui::epaint::RectShape::filled(fr, 2.0, Color32::WHITE)
                        .with_texture(f, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
                );
                widgets::probe(ui, || format!("chipflag:{id}"), fr, None);
                sx = fr.right() + 4.0;
            }
            ui.painter().text(
                pos2(sx, at.y + 1.0),
                Align2::LEFT_TOP,
                ellipsize(ui, sub, &sf, (rect.right() - 10.0 - sx).max(0.0)),
                sf,
                style::DIM,
            );
            (rect, r)
        };
        if view.preview {
            let rest = (at.x + room - x).max(0.0);
            if rest > 60.0 {
                let d = view
                    .pick
                    .as_ref()
                    .map_or(song.difficulty.as_str(), |p| p.difficulty.as_str());
                let diff = difficulty_name(d);
                let (rect, r) = chip(
                    ui,
                    x,
                    rest,
                    "songChip",
                    &song.title,
                    &song.sub,
                    Some((&diff, difficulty_color(d))),
                    None,
                );
                self.chip_card(0, rect, &r);
                widgets::probe(ui, || "chip:song".to_owned(), rect, None);
                self.chip_cover(ui, rect, at.y);
                x = rect.right() + 6.0;
            }
        }
        if view.preview && (at.x + room - x) > 60.0 {
            let room = (at.x + room - x).max(0.0);
            let diff = view.pick.as_ref().map_or_else(
                || difficulty_name(&song.difficulty),
                |p| {
                    format!(
                        "{}{}",
                        difficulty_name(&p.difficulty),
                        if view.sets.len() > 1 || p.characteristic != "Standard" {
                            format!(" · {}", p.characteristic)
                        } else {
                            String::new()
                        }
                    )
                },
            );
            let (rect, r) = chip(ui, x, room, "previewChip", "Difficulty", &diff, None, None);
            let badge = Rect::from_min_size(pos2(rect.left() + 6.0, at.y - 16.0), vec2(32.0, 32.0));
            ui.painter().rect_filled(badge, 8.0, style::ACCENT);
            let characteristic = view
                .pick
                .as_ref()
                .map(|p| p.characteristic.as_str())
                .or_else(|| {
                    view.map_view
                        .as_ref()
                        .map(|m| m.mode.as_str())
                        .filter(|m| !m.is_empty())
                });
            self.icons.paint_characteristic(
                ui,
                characteristic,
                badge.center(),
                22.0,
                17.0,
                Color32::WHITE,
            );
            widgets::probe(
                ui,
                || format!("chip:preview:{}", characteristic.unwrap_or("")),
                badge,
                None,
            );
            let sf = font(11.0, Weight::Regular);
            let dw = text_width(ui, &diff, &sf).min(rect.right() - 10.0 - (badge.right() + 8.0));
            let uy = at.y + 15.0;
            let mut dx = badge.right() + 8.0;
            while dx < badge.right() + 8.0 + dw {
                ui.painter().line_segment(
                    [
                        pos2(dx, uy),
                        pos2((dx + 1.0).min(badge.right() + 8.0 + dw), uy),
                    ],
                    Stroke::new(1.0, style::DIM),
                );
                dx += 3.0;
            }
            self.places.picker.push(rect);
            if r.on_hover_text("Difficulty and characteristic").clicked() {
                self.picker_open = !self.picker_open;
            }
            x = rect.right() + 6.0;
        }
        let rest = (at.x + room - x).max(0.0);
        if rest > 60.0 && !view.preview {
            let diff = difficulty_name(&song.difficulty);
            let (sub, badge) = if sw <= 520.0 {
                ("", None)
            } else {
                (
                    song.sub.as_str(),
                    Some((diff.as_str(), difficulty_color(&song.difficulty))),
                )
            };
            let (rect, r) = chip(ui, x, rest, "songChip", &song.title, sub, badge, None);
            self.chip_card(0, rect, &r);
            widgets::probe(ui, || "chip:song".to_owned(), rect, None);
            self.chip_cover(ui, rect, at.y);
            x = rect.right() + 6.0;
            if let Some(player) = &song.player {
                let rest = (at.x + room - x).max(0.0);
                if rest > 60.0 {
                    let flag = if sw <= 760.0 {
                        None
                    } else {
                        song.player_country.as_deref().and_then(|c| self.flag(c))
                    };
                    let (name, sub, room) = if sw <= 520.0 {
                        ("", "", rest.min(super::PLAYER_CHIP_NARROW))
                    } else if sw <= 760.0 {
                        (player.as_str(), "", rest)
                    } else {
                        (player.as_str(), song.player_sub.as_str(), rest)
                    };
                    let (rect, r) = chip(ui, x, room, "playerChip", name, sub, None, flag);
                    self.chip_card(1, rect, &r);
                    widgets::probe(ui, || "chip:player".to_owned(), rect, None);
                    let img =
                        Rect::from_min_size(pos2(rect.left() + 6.0, at.y - 16.0), vec2(32.0, 32.0));
                    ui.painter()
                        .circle_filled(img.center(), 16.0, rgba(255, 255, 255, 0.06));
                    if let Some((_, Some(tex))) = &self.avatar {
                        ui.painter().add(
                            egui::epaint::RectShape::filled(img, 16.0, Color32::WHITE)
                                .with_texture(
                                    tex.id(),
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                ),
                        );
                    } else {
                        let initial: String =
                            player.chars().take(1).collect::<String>().to_uppercase();
                        ui.painter().text(
                            img.center(),
                            Align2::CENTER_CENTER,
                            initial,
                            font(14.0, Weight::Bold),
                            style::DIM,
                        );
                    }
                    x = rect.right() + 6.0;
                }
            }
        }
        x
    }

    fn chip_cover(&self, ui: &egui::Ui, chip: Rect, cy: f32) {
        let img = Rect::from_min_size(pos2(chip.left() + 6.0, cy - 16.0), vec2(32.0, 32.0));
        ui.painter()
            .rect_filled(img, 8.0, rgba(255, 255, 255, 0.06));
        if let Some((_, Some(tex))) = &self.cover {
            ui.painter().add(
                egui::epaint::RectShape::filled(img, 8.0, Color32::WHITE)
                    .with_texture(tex.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
            );
        }
    }
}
