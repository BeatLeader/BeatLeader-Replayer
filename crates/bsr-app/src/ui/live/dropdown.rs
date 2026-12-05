//! The composer's overlays: the `!` command and `@` name dropdown, the emote picker.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_live::chat::compose::CommandKind;
use bsr_shell_live::chat::Emote;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke};

use super::composer::{DropItem, DROP_MAX_H};
use super::kit;
use super::messages::name_color;
use crate::app::live::{ChatPanel, EmotePicker};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, glass};
use crate::ui::{Action, Ui};

const DROP_ROW_H: f32 = 34.0;
const PICKER_CELL: f32 = 40.0;

/// An emote and its picture now.
type EmoteCell = (Emote, Option<(egui::TextureId, egui::Vec2)>);

impl Ui {
    pub(super) fn live_drop(
        &mut self,
        ui: &egui::Ui,
        overlay: Rect,
        panel: &ChatPanel,
        images: &HashMap<String, Arc<Vec<u8>>>,
        actions: &mut Vec<Action>,
    ) {
        let items = self.drop_items(panel);
        let at = self.live_chat.drop_at.min(items.len() - 1);
        let h = (items.len() as f32 * DROP_ROW_H + 8.0).min(DROP_MAX_H);
        let rect = Rect::from_min_max(pos2(overlay.left(), overlay.bottom() - h), overlay.max);
        let avatars: Vec<Option<egui::TextureId>> = panel
            .chatters
            .iter()
            .map(|c| self.live_texture(&c.avatar, images))
            .collect();
        let mut picked = None;
        egui::Area::new(Id::unique("live-chat-drop"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, 12.0, rgba(16, 16, 24, 0.95));
                widgets::probe(ui, || "live:chat:drop".into(), rect, None);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(4.0)));
                egui::ScrollArea::vertical()
                    .id_salt("live-chat-drop")
                    .max_height(rect.height() - 8.0)
                    .show(&mut child, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        for (k, it) in items.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(rect.width() - 8.0, DROP_ROW_H),
                                Sense::CLICK,
                            );
                            if k == at || resp.hovered() {
                                ui.painter().rect_filled(r, 8.0, style::ACCENT_SOFT);
                                ui.painter().rect_stroke(
                                    r,
                                    8.0,
                                    Stroke::new(1.0, style::ACCENT),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            drop_row(ui, r, it, panel, &avatars);
                            widgets::probe(ui, || format!("live:chat:drop:{k}"), r, Some(k == at));
                            if resp.clicked() {
                                picked = Some(k);
                            }
                        }
                    });
            });
        if let Some(k) = picked {
            self.pick_drop(k, panel, actions);
        }
    }

    pub(super) fn live_picker(
        &mut self,
        ui: &egui::Ui,
        overlay: Rect,
        picker: &EmotePicker,
        button: Option<Rect>,
        images: &HashMap<String, Arc<Vec<u8>>>,
    ) {
        let rect = overlay;
        let mut groups: Vec<(String, Vec<EmoteCell>)> = Vec::new();
        for (title, list) in [
            (picker.channel_title.clone(), &picker.channel),
            ("BeatLeader emotes".to_owned(), &picker.global),
        ] {
            if list.is_empty() {
                continue;
            }
            let cells = list
                .iter()
                .map(|e| (e.clone(), self.live_picture(&e.url, images)))
                .collect();
            groups.push((title, cells));
        }
        let mut chosen = None;
        let area = egui::Area::new(Id::unique("live-chat-picker"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, 12.0, rgba(16, 16, 24, 0.95));
                widgets::probe(ui, || "live:chat:picker".into(), rect, None);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(4.0)));
                egui::ScrollArea::vertical()
                    .id_salt("live-chat-picker")
                    .show(&mut child, |ui| {
                        let w = rect.width() - 8.0;
                        let columns = ((w / PICKER_CELL).floor() as usize).max(1);
                        let cell = w / columns as f32;
                        for (title, cells) in &groups {
                            ui.add_space(6.0);
                            kit::section(ui, title, true);
                            for row in cells.chunks(columns) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    for (e, texture) in row {
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(cell, PICKER_CELL),
                                            Sense::CLICK,
                                        );
                                        let resp = resp.on_hover_text(&e.code);
                                        if resp.hovered() {
                                            ui.painter().rect_filled(
                                                r.shrink(2.0),
                                                8.0,
                                                rgba(255, 255, 255, 0.1),
                                            );
                                        }
                                        match texture {
                                            Some((id, size)) => {
                                                let scale =
                                                    (32.0 / size.x.max(size.y).max(1.0)).min(1.0);
                                                let img = Rect::from_center_size(
                                                    r.center(),
                                                    *size * scale,
                                                );
                                                egui::Image::new((*id, img.size()))
                                                    .paint_at(ui, img);
                                            }
                                            None => {
                                                ui.painter().text(
                                                    r.center(),
                                                    Align2::CENTER_CENTER,
                                                    ellipsize(
                                                        ui,
                                                        &e.code,
                                                        &font(10.0, Weight::Regular),
                                                        cell - 4.0,
                                                    ),
                                                    font(10.0, Weight::Regular),
                                                    style::DIM,
                                                );
                                            }
                                        }
                                        widgets::probe(
                                            ui,
                                            || format!("live:chat:emote:{}", e.code),
                                            r,
                                            None,
                                        );
                                        if resp.clicked() {
                                            chosen = Some(e.code.clone());
                                        }
                                    }
                                });
                            }
                        }
                    });
            });
        if let Some(code) = chosen {
            self.insert_emote(&code);
            return;
        }
        let outside = ui.input(|i| {
            i.pointer.any_click()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !area.response.rect.contains(p) && !button.is_some_and(|b| b.contains(p))
                })
        });
        if outside {
            self.live_chat.picker_open = false;
        }
    }
}

fn drop_row(
    ui: &egui::Ui,
    r: Rect,
    item: &DropItem,
    panel: &ChatPanel,
    avatars: &[Option<egui::TextureId>],
) {
    let cy = r.center().y;
    let mut x = r.left() + 8.0;
    let right = r.right() - 8.0;
    match item {
        DropItem::Command {
            word,
            usage,
            description,
            kind,
            ..
        } => {
            let f = font(12.0, Weight::Regular);
            let galley = ui.painter().layout_no_wrap(
                word.clone(),
                f.clone(),
                Color32::from_rgb(0xff, 0xd2, 0x8a),
            );
            let chip = Rect::from_min_size(
                pos2(x, cy - galley.size().y / 2.0 - 1.0),
                galley.size() + vec2(8.0, 2.0),
            );
            ui.painter()
                .rect_filled(chip, 4.0, rgba(255, 255, 255, 0.1));
            let w = chip.width();
            ui.painter()
                .galley(chip.min + vec2(4.0, 1.0), galley, Color32::WHITE);
            x += w + 8.0;
            let kind_label = match kind {
                Some(CommandKind::Builtin) => None,
                Some(CommandKind::Streamer) => Some("streamer"),
                _ => Some("custom"),
            };
            let mut end = right;
            if let Some(label) = kind_label {
                let kf = font(10.0, Weight::Regular);
                let kw = widgets::text_width(ui, label, &kf) + 12.0;
                let kr = Rect::from_center_size(pos2(right - kw / 2.0, cy), vec2(kw, 16.0));
                ui.painter().rect_stroke(
                    kr,
                    8.0,
                    Stroke::new(1.0, style::BORDER),
                    egui::StrokeKind::Inside,
                );
                ui.painter()
                    .text(kr.center(), Align2::CENTER_CENTER, label, kf, style::FAINT);
                end = kr.left() - 8.0;
            }
            if !usage.is_empty() {
                let shown = ellipsize(ui, usage, &f, (end - x).max(0.0));
                x = ui
                    .painter()
                    .text(
                        pos2(x, cy),
                        Align2::LEFT_CENTER,
                        shown,
                        f.clone(),
                        style::FAINT,
                    )
                    .right()
                    + 8.0;
            }
            if !description.is_empty() && end > x {
                let shown = ellipsize(ui, description, &f, end - x);
                ui.painter()
                    .text(pos2(x, cy), Align2::LEFT_CENTER, shown, f, style::DIM);
            }
        }
        DropItem::Mention(i) => {
            let u = &panel.chatters[*i];
            let alpha = if u.online { 1.0 } else { 0.72 };
            let a = Rect::from_center_size(pos2(x + 11.0, cy), vec2(22.0, 22.0));
            ui.painter()
                .circle_filled(a.center(), 11.0, rgba(255, 255, 255, 0.12));
            if let Some(id) = avatars.get(*i).copied().flatten() {
                egui::Image::new((id, a.size()))
                    .corner_radius(11.0)
                    .tint(Color32::WHITE.gamma_multiply(alpha))
                    .paint_at(ui, a);
            }
            x = a.right() + 8.0;
            if let Some((text, color)) = u.badge {
                let bf = font(9.0, Weight::Bold);
                let bw = widgets::text_width(ui, text, &bf) + 8.0;
                let br = Rect::from_center_size(pos2(x + bw / 2.0, cy), vec2(bw, 14.0));
                ui.painter()
                    .rect_filled(br, 4.0, name_color(color).gamma_multiply(alpha));
                ui.painter().text(
                    br.center(),
                    Align2::CENTER_CENTER,
                    text,
                    bf,
                    Color32::from_rgb(0x11, 0x11, 0x11),
                );
                x = br.right() + 8.0;
            }
            let name = ui.painter().text(
                pos2(x, cy),
                Align2::LEFT_CENTER,
                &u.name,
                font(13.0, Weight::Bold),
                style::TEXT.gamma_multiply(alpha),
            );
            ui.painter().text(
                pos2(name.right() + 8.0, cy),
                Align2::LEFT_CENTER,
                if u.online { "here" } else { "left" },
                font(12.0, Weight::Regular),
                style::FAINT,
            );
        }
    }
}
