//! The map view's tools in the bar (web/map-view.js, leaderboard.js): the two seek-precision boxes, the leaderboard of
//! the shown difficulty (a row the pointer rests on is fetched ahead), and a map-view replay's way back to the preview.

use std::sync::Arc;

use bsr_shell::mapview;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::style::{self, font, rgba, Weight};
use super::widgets::{bar_button, ellipsize, glass, text_width};
use super::{difficulty_name, Action, Ui};

/// .lbRow.pending: a 1.1 s ease-in-out pulse between white 0.05 and --accent-soft (without motion the accent's tint).
pub(super) fn pending_fill(ctx: &egui::Context) -> Color32 {
    let to = style::ACCENT_SOFT;
    if super::widgets::MOTION.load(std::sync::atomic::Ordering::Relaxed) == 2 {
        return to;
    }
    ctx.request_repaint();
    let s = (ctx.input(|i| i.time) % 2.2 / 1.1) as f32;
    let k = if s <= 1.0 { s } else { 2.0 - s };
    let e = k * k * (3.0 - 2.0 * k);
    let from = rgba(255, 255, 255, 0.05);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * e).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
        mix(from.a(), to.a()),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct LbRow {
    pub id: String,
    pub rank: u64,
    pub name: String,
    pub avatar_url: String,
    pub avatar: Option<Arc<Vec<u8>>>,
    pub country: String,
    pub accuracy: f64,
    pub pp: f64,
    pub modifiers: String,
    pub fc: bool,
}

/// The list as the app has it for the shown difficulty and page.
#[derive(Clone, Debug, PartialEq)]
pub enum LbState {
    /// A map without its BeatSaver hash (a zip, a local folder).
    NoHash,
    Loading,
    Failed,
    /// The difficulty has no BeatLeader leaderboard.
    NoBoard,
    Page {
        id: String,
        page: u32,
        pages: u32,
        rows: Vec<LbRow>,
    },
}

#[derive(Clone, Debug)]
pub struct MapViewUi {
    /// A replay inside the map view.
    pub replay: bool,
    /// The score playing.
    pub current: Option<String>,
    /// The switch under way: "preview" or the score's id (its row pulses).
    pub pending: Option<String>,
    pub precision: [[u32; 2]; 2],
    pub difficulty: String,
    pub mode: String,
    pub lb: Option<LbState>,
    /// A map with its BeatSaver hash, or a local / zip map whose SongCore hash BeatLeader knows.
    pub lb_button: bool,
}

const LB_W: f32 = 420.0;
const ROW_GAP: f32 = 2.0;
const PREFETCH_MS: u128 = 150;

macro_rules! flag_table {
    () => {
        include!(concat!(env!("OUT_DIR"), "/flags.rs"))
    };
}
/// web/assets/flags/<cc>.png, embedded at build time (build.rs).
const FLAGS: &[(&str, &[u8])] = &flag_table!();

impl Ui {
    /// A value's, the slash's and "Ctrl"'s widths, and the precision group's.
    fn precision_metrics(&self, ui: &egui::Ui) -> (f32, f32, f32, f32) {
        let vf = font(13.0, Weight::Semibold);
        let value_w = (2.4 * text_width(ui, "0", &vf)).round();
        let slash_w = text_width(ui, "/", &font(12.0, Weight::Regular));
        let ctrl_w = text_width(ui, "Ctrl", &font(10.0, Weight::Semibold)) + 6.0;
        let box_w = 1.0 + 3.0 + value_w + slash_w + value_w + 3.0 + 1.0;
        (
            value_w,
            slash_w,
            ctrl_w,
            8.0 + 10.0 + 6.0 + box_w + 6.0 + ctrl_w + box_w + 8.0,
        )
    }

    /// The width of the precision group and the trophy button.
    pub(super) fn map_view_tools_width(&self, ui: &egui::Ui) -> f32 {
        self.precision_metrics(ui).3 + 6.0 + 40.0 + 6.0
    }

    /// The tools at `x` on the bar's row (centre `cy`).
    pub(super) fn map_view_tools(
        &mut self,
        ui: &mut egui::Ui,
        x: f32,
        cy: f32,
        mv: &MapViewUi,
        actions: &mut Vec<Action>,
    ) {
        let (value_w, slash_w, ctrl_w, w) = self.precision_metrics(ui);
        let group = Rect::from_min_size(pos2(x, cy - 22.0), vec2(w, 44.0));
        ui.painter()
            .rect_filled(group, 12.0, rgba(255, 255, 255, 0.05));
        // The icon: a small up-down arrow.
        let ic = pos2(group.left() + 8.0 + 5.0, cy);
        let faint = style::FAINT;
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                ic + vec2(0.0, -7.0),
                ic + vec2(4.0, -2.5),
                ic + vec2(-4.0, -2.5),
            ],
            faint,
            Stroke::NONE,
        ));
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                ic + vec2(0.0, 7.0),
                ic + vec2(-4.0, 2.5),
                ic + vec2(4.0, 2.5),
            ],
            faint,
            Stroke::NONE,
        ));
        let mut bx = group.left() + 8.0 + 10.0 + 6.0;
        let mut values = mv.precision;
        let mut changed = false;
        for b in 0..2 {
            let extra = if b == 1 { ctrl_w } else { 0.0 };
            let box_w = 1.0 + 3.0 + value_w + slash_w + value_w + 3.0 + 1.0 + extra;
            let br = Rect::from_min_size(pos2(bx, cy - 15.0), vec2(box_w, 30.0));
            let hovered = ui.rect_contains_pointer(br);
            let editing = self.precision_edit.as_ref().is_some_and(|e| e.0 == b);
            ui.painter().rect_filled(br, 8.0, rgba(0, 0, 0, 0.32));
            ui.painter().rect_stroke(
                br,
                8.0,
                Stroke::new(
                    1.0,
                    if hovered || editing {
                        rgba(232, 49, 125, 0.7)
                    } else {
                        rgba(255, 255, 255, 0.14)
                    },
                ),
                StrokeKind::Inside,
            );
            let tip = if b == 0 {
                "Mouse wheel over the scene: steps of this many beats (scroll over a value: x2 / ÷2, Shift + scroll: ±1)"
            } else {
                "Ctrl + mouse wheel over the scene: steps of this many beats (scroll over a value: x2 / ÷2, Shift + scroll: ±1)"
            };
            let mut vx = br.left() + 4.0;
            if b == 1 {
                ui.painter().text(
                    pos2(vx + 2.0, cy),
                    Align2::LEFT_CENTER,
                    "Ctrl",
                    font(10.0, Weight::Semibold),
                    faint,
                );
                vx += ctrl_w;
            }
            for part in 0..2 {
                let vr = Rect::from_min_size(pos2(vx, cy - 11.0), vec2(value_w, 22.0));
                let id = Id::unique("precision").with(b).with(part);
                let r = ui.interact(vr, id, Sense::CLICK).on_hover_text(tip);
                let focused = self
                    .precision_edit
                    .as_ref()
                    .is_some_and(|e| e.0 == b && e.1 == part);
                if focused {
                    ui.painter().rect_filled(vr, 5.0, style::ACCENT);
                } else if r.hovered() {
                    ui.painter().rect_filled(vr, 5.0, rgba(255, 255, 255, 0.08));
                }
                let shown = match &self.precision_edit {
                    Some((eb, ep, text)) if *eb == b && *ep == part && !text.is_empty() => {
                        text.clone()
                    }
                    _ => values[b][part].to_string(),
                };
                ui.painter().text(
                    vr.center(),
                    Align2::CENTER_CENTER,
                    shown,
                    font(13.0, Weight::Semibold),
                    if focused { Color32::WHITE } else { style::TEXT },
                );
                if r.hovered() {
                    ui.ctx().set_cursor_icon(if focused {
                        egui::CursorIcon::Text
                    } else {
                        egui::CursorIcon::ResizeVertical
                    });
                    // The wheel over a value: x2 / ÷2, Shift ±1.
                    let wheel = ui.ctx().input(|i| {
                        i.events
                            .iter()
                            .filter_map(|e| match e {
                                egui::Event::MouseWheel {
                                    delta, modifiers, ..
                                } => Some((
                                    if delta.y != 0.0 {
                                        delta.y
                                    } else if modifiers.shift {
                                        delta.x
                                    } else {
                                        0.0
                                    },
                                    modifiers.shift,
                                )),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                    });
                    for (d, shift) in wheel {
                        if d == 0.0 {
                            continue;
                        }
                        // egui's delta moves the content: positive is the wheel up (the page's deltaY < 0).
                        let up = d > 0.0;
                        values[b][part] = if shift {
                            mapview::nudge_value(values[b][part], up)
                        } else {
                            mapview::scale_value(values[b][part], up)
                        };
                        changed = true;
                    }
                }
                if r.clicked() {
                    self.commit_precision(&mut values, &mut changed);
                    self.precision_edit = Some((b, part, String::new()));
                }
                vx += value_w;
                if part == 0 {
                    ui.painter().text(
                        pos2(vx + slash_w / 2.0, cy),
                        Align2::CENTER_CENTER,
                        "/",
                        font(12.0, Weight::Regular),
                        faint,
                    );
                    vx += slash_w;
                }
            }
            bx = br.right() + 6.0;
        }
        // The edited value's keys: digits, ↑ / ↓ x2 / ÷2 (Shift ±1), PageUp / PageDown, Home / End, Enter / Esc.
        if let Some((b, part, _)) = self.precision_edit.clone() {
            let events = ui.ctx().input(|i| i.events.clone());
            let mut close = None;
            for e in events {
                match e {
                    egui::Event::Text(t) => {
                        if let Some((_, _, text)) = &mut self.precision_edit {
                            for c in t.chars().filter(char::is_ascii_digit) {
                                if text.len() < 2 {
                                    text.push(c);
                                }
                            }
                        }
                    }
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let v = values[b][part];
                        let next = match key {
                            egui::Key::ArrowUp | egui::Key::ArrowDown => Some(if modifiers.shift {
                                mapview::nudge_value(v, key == egui::Key::ArrowUp)
                            } else {
                                mapview::scale_value(v, key == egui::Key::ArrowUp)
                            }),
                            egui::Key::PageUp | egui::Key::PageDown => {
                                Some(mapview::scale_value(v, key == egui::Key::PageUp))
                            }
                            egui::Key::Home => Some(mapview::PRECISION_MIN),
                            egui::Key::End => Some(mapview::PRECISION_MAX),
                            egui::Key::Enter => {
                                close = Some(true);
                                None
                            }
                            egui::Key::Escape => {
                                close = Some(false);
                                None
                            }
                            egui::Key::Backspace => {
                                if let Some((_, _, text)) = &mut self.precision_edit {
                                    text.pop();
                                }
                                None
                            }
                            _ => None,
                        };
                        if let Some(n) = next {
                            values[b][part] = n;
                            changed = true;
                            if let Some(e) = &mut self.precision_edit {
                                e.2.clear();
                            }
                        }
                    }
                    _ => {}
                }
            }
            match close {
                Some(true) => self.commit_precision(&mut values, &mut changed),
                Some(false) => self.precision_edit = None,
                None => {}
            }
            // A press elsewhere commits it (the input's blur).
            if self.precision_edit.is_some()
                && ui.ctx().input(|i| i.pointer.any_pressed())
                && !ui
                    .ctx()
                    .input(|i| i.pointer.interact_pos())
                    .is_some_and(|p| group.contains(p))
            {
                self.commit_precision(&mut values, &mut changed);
            }
        }
        if changed && values != mv.precision {
            actions.push(Action::Precision(values));
        }
        let lb = Rect::from_min_size(pos2(group.right() + 6.0, cy - 20.0), vec2(40.0, 40.0));
        if !mv.lb_button {
            self.lb_open = false;
        } else if bar_button(
            ui,
            &mut self.icons,
            lb,
            Id::unique("lbButton"),
            "trophy",
            self.lb_open,
        )
        .on_hover_text("BeatLeader leaderboard of this difficulty")
        .clicked()
        {
            self.lb_open = !self.lb_open;
            self.popover = None;
        }
        if mv.lb_button {
            super::widgets::probe(ui, || "button:leaderboard".into(), lb, Some(self.lb_open));
            self.places.lb.push(lb);
        }
        self.lb_anchor = lb;
    }

    /// The typed text into the value (empty or not a number keeps the value).
    fn commit_precision(&mut self, values: &mut [[u32; 2]; 2], changed: &mut bool) {
        if let Some((b, part, text)) = self.precision_edit.take() {
            if let Some(v) = mapview::clamp_text(&text) {
                values[b][part] = v;
                *changed = true;
            }
        }
    }

    /// The flag of a country code (None: no such file).
    pub(super) fn flag(&mut self, cc: &str) -> Option<egui::TextureId> {
        let cc = cc.to_lowercase();
        if let Some(t) = self.flags.get(&cc) {
            return t.as_ref().map(|t| t.id());
        }
        let tex = FLAGS
            .iter()
            .find(|(n, _)| *n == cc)
            .and_then(|(_, png)| image::load_from_memory(png).ok())
            .map(|img| {
                let img = img.to_rgba8();
                self.ctx.load_texture(
                    format!("flag-{cc}"),
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                )
            });
        let id = tex.as_ref().map(|t| t.id());
        self.flags.insert(cc, tex);
        id
    }

    fn avatar(&mut self, url: &str, bytes: &[u8]) -> Option<egui::TextureId> {
        if let Some(t) = self.avatars.get(url) {
            return t.as_ref().map(|t| t.id());
        }
        let tex = image::load_from_memory(bytes).ok().map(|img| {
            let img = img.thumbnail(64, 64).to_rgba8();
            self.ctx.load_texture(
                format!("avatar-{url}"),
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let id = tex.as_ref().map(|t| t.id());
        self.avatars.insert(url.to_owned(), tex);
        id
    }

    /// The leaderboard's popover over its button; asks for its page every frame while open (the app fetches what it
    /// lacks).
    pub(super) fn leaderboard(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        mv: &MapViewUi,
        actions: &mut Vec<Action>,
    ) {
        if self.lb_anchor == Rect::NOTHING {
            return;
        }
        actions.push(Action::Leaderboard(self.lb_page));
        let w = LB_W.min(screen.width() - 2.0 * style::GUTTER);
        let list_max = 420f32.min(screen.height() - style::BAR_H - 140.0).max(80.0);
        let rows: Vec<LbRow> = match &mv.lb {
            Some(LbState::Page { rows, .. }) => rows.clone(),
            _ => Vec::new(),
        };
        let row_h = |r: &LbRow| if r.modifiers.is_empty() { 36.0 } else { 42.0 };
        let mut content = rows.iter().map(|r| row_h(r) + ROW_GAP).sum::<f32>();
        if mv.replay {
            content += 36.0 + 4.0;
        }
        let empty = match &mv.lb {
            None | Some(LbState::Loading) => Some("Loading…"),
            Some(LbState::Failed) => Some("The leaderboard did not load."),
            Some(LbState::NoBoard) => Some("This difficulty has no BeatLeader leaderboard."),
            Some(LbState::NoHash) => Some("A map without its BeatSaver hash (a zip or your own folder) has no BeatLeader leaderboard here."),
            Some(LbState::Page { rows, .. }) if rows.is_empty() => Some("No scores yet."),
            _ => None,
        };
        let empty_h = if empty.is_some() { 34.0 } else { 0.0 };
        let list_h = (content + empty_h).min(list_max);
        let paged = matches!(mv.lb, Some(LbState::Page { .. }));
        let h = 12.0 + 22.0 + 6.0 + list_h + if paged { 8.0 + 28.0 } else { 0.0 } + 12.0;
        let left = self
            .lb_anchor
            .left()
            .min(screen.right() - style::GUTTER - w)
            .max(screen.left() + style::GUTTER);
        let rect = Rect::from_min_size(pos2(left, self.lb_anchor.top() - 14.0 - h), vec2(w, h));
        let mut close = false;
        // The popover and the bridge down to its button.
        self.places.lb.push(rect.union(self.lb_anchor));
        egui::Area::new(Id::unique("leaderboard")).fixed_pos(rect.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
            glass(ui, rect, style::RADIUS, style::PANEL);
            let inner = rect.shrink(12.0);
            let t = ui.painter().text(pos2(inner.left() + 4.0, inner.top() + 10.0), Align2::LEFT_CENTER, "Leaderboard", font(13.0, Weight::Semibold), style::TEXT);
            let diff = format!("{}{}", difficulty_name(&mv.difficulty), if !mv.mode.is_empty() && mv.mode != "Standard" { format!(" · {}", mv.mode) } else { String::new() });
            ui.painter().text(pos2(inner.right() - 4.0, t.center().y), Align2::RIGHT_CENTER, diff, font(13.0, Weight::Regular), style::DIM);
            let list = Rect::from_min_size(pos2(inner.left(), inner.top() + 28.0), vec2(inner.width(), list_h));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
            egui::ScrollArea::vertical().id_salt("lb-list").max_height(list_h).auto_shrink([false, false]).show(&mut child, |ui| {
                let top = ui.cursor().top();
                let mut y = top;
                let width = ui.available_width();
                let x0 = ui.cursor().left();
                if mv.replay {
                    let r = Rect::from_min_size(pos2(x0, y), vec2(width, 36.0));
                    let resp = ui.interact(r, Id::unique("lb-preview"), Sense::CLICK).on_hover_text("Back to the map preview (auto-cut), at this time");
                    super::widgets::probe(ui, || "lb:preview".to_owned(), r, None);
                    if mv.pending.as_deref() == Some("preview") {
                        ui.painter().rect_filled(r, 10.0, pending_fill(ui.ctx()));
                        super::widgets::probe(ui, || "lb:pending:preview".to_owned(), r, None);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 10.0, rgba(255, 255, 255, 0.09));
                    }
                    let ic = Rect::from_min_size(pos2(r.left() + 8.0, r.center().y - 13.0), vec2(26.0, 26.0));
                    ui.painter().rect_filled(ic, 7.0, style::ACCENT);
                    self.icons.paint(ui, "cube", ic.shrink(5.0), Color32::WHITE);
                    ui.painter().text(pos2(ic.right() + 10.0, r.center().y), Align2::LEFT_CENTER, "Map preview", font(13.0, Weight::Semibold), style::TEXT);
                    ui.painter().text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, "Every note cut on its beat", font(10.5, Weight::Regular), style::FAINT);
                    if resp.clicked() {
                        close = true;
                        actions.push(Action::BackToPreview);
                    }
                    y += 36.0 + 4.0;
                }
                if let Some(e) = empty {
                    let g = ui.painter().layout(e.to_owned(), font(13.0, Weight::Regular), style::DIM, width - 8.0);
                    ui.painter().galley(pos2(x0 + 4.0, y + 6.0), g, style::DIM);
                    y += empty_h;
                }
                let mut hovered_row = None;
                for (i, s) in rows.iter().enumerate() {
                    let rh = row_h(s);
                    let r = Rect::from_min_size(pos2(x0, y), vec2(width, rh));
                    y += rh + ROW_GAP;
                    let on = mv.current.as_deref() == Some(s.id.as_str());
                    let resp = ui.interact(r, Id::unique("lb-row").with(i), Sense::CLICK).on_hover_text(if on { "Playing now".to_owned() } else { format!("Watch {}'s replay from here (a right click: add it to a playlist)", s.name) });
                    super::widgets::probe(ui, || format!("lb:row:{i}"), r, Some(on));
                    // The pending pulse goes over the current row's fill.
                    let pending = mv.pending.as_deref() == Some(s.id.as_str());
                    if pending {
                        super::widgets::probe(ui, || format!("lb:pending:{i}"), r, None);
                    }
                    if on || pending {
                        ui.painter().rect_filled(r, 10.0, if pending { pending_fill(ui.ctx()) } else { style::ACCENT_SOFT });
                        if on {
                            ui.painter().with_clip_rect(r).rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, style::ACCENT);
                        }
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 10.0, rgba(255, 255, 255, 0.09));
                    }
                    if resp.hovered() && !on {
                        hovered_row = Some(s.id.clone());
                    }
                    // Rank 30 | avatar 26 | name | accuracy | pp (min 64), the modifiers under the name.
                    let line1 = if s.modifiers.is_empty() { r.center().y } else { r.top() + 5.0 + 9.0 };
                    let rank_right = r.left() + 8.0 + 30.0;
                    ui.painter().text(pos2(rank_right, r.center().y), Align2::RIGHT_CENTER, s.rank.to_string(), font(13.0, Weight::Semibold), style::DIM);
                    let av = Rect::from_center_size(pos2(rank_right + 8.0 + 13.0, r.center().y), vec2(26.0, 26.0));
                    let tex = s.avatar.as_ref().and_then(|b| self.avatar(&s.avatar_url, b));
                    match tex {
                        Some(t) => {
                            ui.painter().add(egui::epaint::RectShape::filled(av, 13.0, Color32::WHITE).with_texture(t, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
                        }
                        None => {
                            ui.painter().circle_filled(av.center(), 13.0, rgba(255, 255, 255, 0.06));
                        }
                    }
                    let pp_text = if s.pp > 0.0 { format!("{}pp", bsr_shell::json::js_to_fixed(s.pp, 2)) } else { String::new() };
                    let ppf = font(12.0, Weight::Regular);
                    let pp_w = text_width(ui, &pp_text, &ppf).max(64.0);
                    let pp_right = r.right() - 8.0;
                    ui.painter().text(pos2(pp_right, line1), Align2::RIGHT_CENTER, &pp_text, ppf, Color32::from_rgb(0xa8, 0xb1, 0xff));
                    let accf = font(13.0, Weight::Semibold);
                    let acc = format!("{}%", bsr_shell::json::js_to_fixed(s.accuracy * 100.0, 2));
                    let fc_w = if s.fc { text_width(ui, " FC", &font(10.0, Weight::Bold)) } else { 0.0 };
                    let acc_right = pp_right - pp_w - 8.0;
                    if s.fc {
                        ui.painter().text(pos2(acc_right, line1), Align2::RIGHT_CENTER, " FC", font(10.0, Weight::Bold), Color32::from_rgb(0x8f, 0xf0, 0xa4));
                    }
                    let acc_w = text_width(ui, &acc, &accf);
                    ui.painter().text(pos2(acc_right - fc_w, line1), Align2::RIGHT_CENTER, &acc, accf, style::TEXT);
                    let mut nx = av.right() + 8.0;
                    let name_end = acc_right - fc_w - acc_w - 8.0;
                    if !s.country.is_empty() {
                        if let Some(f) = self.flag(&s.country) {
                            let fr = Rect::from_min_size(pos2(nx, line1 - 6.0), vec2(16.0, 12.0));
                            ui.painter().image(f, fr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            nx = fr.right() + 5.0;
                        }
                    }
                    let nf = font(13.0, Weight::Semibold);
                    ui.painter().text(pos2(nx, line1), Align2::LEFT_CENTER, ellipsize(ui, &s.name, &nf, (name_end - nx).max(0.0)), nf, style::TEXT);
                    if !s.modifiers.is_empty() {
                        ui.painter().text(pos2(av.right() + 8.0, r.bottom() - 5.0 - 7.0), Align2::LEFT_CENTER, s.modifiers.replace(',', " "), font(10.5, Weight::Regular), style::FAINT);
                    }
                    // A right click: "Add to playlist" with this score.
                    if resp.secondary_clicked() {
                        self.picker = super::playlist::row_target(self.add_base.as_ref(), &mv.difficulty, &mv.mode, &s.id).map(|t| (Some(t), None));
                    }
                    if resp.clicked() && !on {
                        actions.push(Action::OpenScore(s.id.clone()));
                        // In a narrow window the list covers the scene; a wide one keeps it for the next switch.
                        if screen.width() <= 520.0 {
                            close = true;
                        }
                    }
                }
                // A row the pointer rests on: its score and replay fetched ahead.
                match (&hovered_row, &self.lb_hover) {
                    (Some(id), Some((h, at, sent))) if h == id => {
                        if !*sent && at.elapsed().as_millis() >= PREFETCH_MS {
                            actions.push(Action::Prefetch(id.clone()));
                            self.lb_hover = Some((h.clone(), *at, true));
                        }
                    }
                    (Some(id), _) => self.lb_hover = Some((id.clone(), std::time::Instant::now(), false)),
                    (None, _) => self.lb_hover = None,
                }
                ui.allocate_space(vec2(width, (y - top).max(0.0)));
            });
            if let Some(LbState::Page { id, page, pages, .. }) = &mv.lb {
                let ny = list.bottom() + 8.0;
                let bf = font(13.0, Weight::Semibold);
                let nav = |ui: &egui::Ui, x: f32, label: &str, enabled: bool, key: &str| -> bool {
                    let r = Rect::from_min_size(pos2(x, ny), vec2(34.0, 28.0));
                    let resp = ui.interact(r, Id::unique("lb-nav").with(key), if enabled { Sense::CLICK } else { Sense::hover() });
                    ui.painter().rect_filled(r, 9.0, if enabled && resp.hovered() { rgba(255, 255, 255, 0.12) } else { rgba(255, 255, 255, 0.06) });
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, bf.clone(), if enabled { style::TEXT } else { style::FAINT });
                    enabled && resp.clicked()
                };
                if nav(ui, inner.left(), "‹", *page > 1, "prev") {
                    self.lb_page = page - 1;
                }
                let pt = ui.painter().text(pos2(inner.left() + 34.0 + 8.0, ny + 14.0), Align2::LEFT_CENTER, format!("Page {page} / {pages}"), font(12.0, Weight::Regular), style::DIM);
                if nav(ui, pt.right() + 8.0, "›", page < pages, "next") {
                    self.lb_page = page + 1;
                }
                let lf = font(12.0, Weight::Regular);
                let lw = text_width(ui, "BeatLeader", &lf) + 4.0 + 12.0;
                let lr = Rect::from_min_size(pos2(inner.right() - lw, ny + 4.0), vec2(lw, 20.0));
                let resp = ui.interact(lr, Id::unique("lb-site"), Sense::CLICK).on_hover_text("This leaderboard on beatleader.com (your browser)");
                let c = if resp.hovered() { style::TEXT } else { style::DIM };
                ui.painter().text(pos2(lr.left(), lr.center().y), Align2::LEFT_CENTER, "BeatLeader", lf, c);
                self.icons.paint(ui, "up-right", Rect::from_min_size(pos2(lr.right() - 12.0, lr.center().y - 6.0), vec2(12.0, 12.0)), c);
                if resp.clicked() {
                    actions.push(Action::OpenUrl(format!("https://beatleader.com/leaderboard/global/{id}/{page}")));
                }
            }
        });
        if close {
            self.lb_open = false;
        }
    }

    /// A map-view replay's way back to the preview: a chip at `x`.
    pub(super) fn back_chip(
        &mut self,
        ui: &mut egui::Ui,
        x: f32,
        cy: f32,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let tf = font(13.0, Weight::Semibold);
        let sf = font(11.0, Weight::Regular);
        let w = 6.0
            + 32.0
            + 8.0
            + text_width(ui, "Map preview", &tf).max(text_width(ui, "Back, at this time", &sf))
            + 10.0;
        let rect = Rect::from_min_size(pos2(x, cy - 22.0), vec2(w, 44.0));
        let r = ui
            .interact(rect, Id::unique("backToPreview"), Sense::CLICK)
            .on_hover_text("Back to the map preview, at this time");
        ui.painter().rect_filled(
            rect,
            12.0,
            if r.hovered() {
                rgba(255, 255, 255, 0.12)
            } else {
                rgba(255, 255, 255, 0.05)
            },
        );
        self.icons.paint(
            ui,
            "arrow-left",
            Rect::from_center_size(pos2(rect.left() + 6.0 + 16.0, cy), vec2(18.0, 18.0)),
            style::TEXT,
        );
        let tx = rect.left() + 6.0 + 32.0 + 8.0;
        ui.painter().text(
            pos2(tx, cy - 1.0),
            Align2::LEFT_BOTTOM,
            "Map preview",
            tf,
            style::TEXT,
        );
        ui.painter().text(
            pos2(tx, cy + 1.0),
            Align2::LEFT_TOP,
            "Back, at this time",
            sf,
            style::DIM,
        );
        if r.clicked() {
            actions.push(Action::BackToPreview);
        }
        rect.right() + 6.0
    }
}
