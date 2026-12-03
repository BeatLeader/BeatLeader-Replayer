//! The start page's lists under the open box (web/start.js): the tab's trending list from the BeatLeader API, or My maps
//! (web/maps-folder.js); a click opens the score or the map's preview.

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::style::{self, font, rgba, Weight};
use super::widgets::{ellipsize, glass};
use super::{difficulty_color, difficulty_name, Action, StartList, Ui, View};

const ROW_H: f32 = 62.0;

impl Ui {
    pub(super) fn start_cover(&mut self, url: &str, bytes: &[u8]) -> Option<egui::TextureId> {
        if let Some(t) = self.start_covers.get(url) {
            return t.as_ref().map(|t| t.id());
        }
        let tex = image::load_from_memory(bytes).ok().map(|img| {
            let img = img.thumbnail(128, 128).to_rgba8();
            self.ctx.load_texture(
                format!("start-{url}"),
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let id = tex.as_ref().map(|t| t.id());
        self.start_covers.insert(url.to_owned(), tex);
        id
    }

    /// The Maps tab's Trending / My maps switch at the header's right.
    fn source_switch(&mut self, ui: &egui::Ui, rect: Rect, local: bool, actions: &mut Vec<Action>) {
        let labels = ["Trending", "My maps"];
        let seg_w = labels
            .iter()
            .map(|l| super::widgets::text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
            .sum::<f32>()
            + 6.0;
        let (_, c) = super::widgets::segmented(
            ui,
            pos2(rect.right() - 12.0 - seg_w, rect.top() + 10.0),
            Id::unique("map-source"),
            &labels,
            local as usize,
            true,
            12.0,
        );
        if let Some(i) = c {
            actions.push(Action::MapsLocal(i == 1));
        }
    }

    /// The tab's list below the open box's card (`bottom`: the room's end).
    pub(super) fn start_list(
        &mut self,
        ctx: &egui::Context,
        left: f32,
        top: f32,
        w: f32,
        bottom: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let which = self.open_maps as usize;
        if which == 1 && view.my_maps.local {
            self.my_maps(ctx, left, top, w, bottom, view, actions);
            return;
        }
        let Some(list) = &view.start[which] else {
            actions.push(Action::LoadList(which));
            return;
        };
        let items = match list {
            StartList::Items(items) => items.clone(),
            _ => Vec::new(),
        };
        let cols = if ctx.content_rect().width() <= 640.0 {
            1
        } else {
            2
        };
        let maps = which == 1;
        egui::Area::new(Id::unique("start-list"))
            .fixed_pos(pos2(left, top))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                // The title wraps in the room its buttons leave; more than two lines make the head taller.
                let mut right = left + w - 12.0;
                let labels = ["Trending", "My maps"];
                if maps {
                    right -= labels
                        .iter()
                        .map(|l| {
                            super::widgets::text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0
                        })
                        .sum::<f32>()
                        + 6.0
                        + 8.0;
                }
                let rf = font(12.0, Weight::Semibold);
                let bw =
                    12.0 + 13.0 + 6.0 + super::widgets::text_width(ui, "Random replay", &rf) + 12.0;
                let title = if maps {
                    "Trending maps · past week"
                } else {
                    "Most viewed replays · past 2 weeks"
                };
                let galley = ui.painter().layout(
                    title.to_owned(),
                    font(13.0, Weight::Semibold),
                    style::DIM,
                    (right - bw - 10.0 - (left + 18.0)).max(60.0),
                );
                let head = (galley.size().y + 10.0).max(44.0);
                let rows = items.len().div_ceil(cols).max(1);
                let fit = (((bottom - top - head - 12.0) / ROW_H).floor() as usize).max(1);
                let rows = rows.min(fit);
                let h = head + 2.0 + rows as f32 * ROW_H + 8.0;
                let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                glass(ui, rect, style::RADIUS, style::PANEL);
                let gy = rect.top() + head / 2.0 + 2.0 - galley.size().y / 2.0;
                ui.painter()
                    .galley(pos2(rect.left() + 18.0, gy), galley, style::DIM);
                if maps {
                    self.source_switch(ui, rect, false, actions);
                }
                let br = Rect::from_min_size(pos2(right - bw, rect.top() + 10.0), vec2(bw, 28.0));
                let clicked =
                    super::widgets::pill(ui, br, Id::unique("start-random"), "", false, 12.0)
                        .on_hover_text("A random BeatLeader replay")
                        .clicked();
                self.icons.paint(
                    ui,
                    "circle-play",
                    Rect::from_min_size(
                        pos2(br.left() + 12.0, br.center().y - 6.5),
                        vec2(13.0, 13.0),
                    ),
                    style::TEXT,
                );
                ui.painter().text(
                    pos2(br.left() + 12.0 + 13.0 + 6.0, br.center().y),
                    Align2::LEFT_CENTER,
                    "Random replay",
                    rf,
                    style::TEXT,
                );
                super::widgets::probe(ui, || "button:startRandom".to_owned(), br, None);
                if clicked {
                    actions.push(Action::Random("start"));
                }
                let body = Rect::from_min_max(
                    pos2(rect.left() + 10.0, rect.top() + head),
                    pos2(rect.right() - 10.0, rect.bottom() - 8.0),
                );
                let empty = match list {
                    StartList::Loading => Some("Loading…"),
                    StartList::Failed => Some("The list did not load."),
                    StartList::Items(i) if i.is_empty() => Some("Nothing here right now."),
                    _ => None,
                };
                if let Some(e) = empty {
                    ui.painter().text(
                        pos2(body.left() + 8.0, body.top() + 20.0),
                        Align2::LEFT_CENTER,
                        e,
                        font(13.0, Weight::Regular),
                        style::FAINT,
                    );
                    return;
                }
                let cw = (body.width() - 8.0 * (cols - 1) as f32) / cols as f32;
                for (i, it) in items.iter().enumerate().take(rows * cols) {
                    let r = Rect::from_min_size(
                        pos2(
                            body.left() + (i % cols) as f32 * (cw + 8.0),
                            body.top() + (i / cols) as f32 * ROW_H,
                        ),
                        vec2(cw, ROW_H - 6.0),
                    );
                    let resp = ui.interact(
                        r,
                        Id::unique("start-item").with(which).with(i),
                        Sense::CLICK,
                    );
                    super::widgets::probe(
                        ui,
                        || format!("start:{}:{i}", if maps { "maps" } else { "replays" }),
                        r,
                        None,
                    );
                    ui.painter().rect_filled(
                        r,
                        12.0,
                        if resp.hovered() {
                            rgba(255, 255, 255, 0.08)
                        } else {
                            rgba(255, 255, 255, 0.03)
                        },
                    );
                    if resp.hovered() {
                        ui.painter().rect_stroke(
                            r,
                            12.0,
                            Stroke::new(1.0, rgba(255, 255, 255, 0.12)),
                            StrokeKind::Inside,
                        );
                    }
                    let cover = Rect::from_min_size(
                        pos2(r.left() + 6.0, r.center().y - 22.0),
                        vec2(44.0, 44.0),
                    );
                    let tex = it
                        .cover
                        .as_ref()
                        .and_then(|b| self.start_cover(&it.cover_url, b));
                    match tex {
                        Some(t) => {
                            ui.painter().add(
                                egui::epaint::RectShape::filled(cover, 8.0, Color32::WHITE)
                                    .with_texture(
                                        t,
                                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    ),
                            );
                        }
                        None => {
                            ui.painter()
                                .rect_filled(cover, 8.0, rgba(255, 255, 255, 0.06));
                        }
                    }
                    // The views / plays at the right.
                    let sf = font(12.0, Weight::Semibold);
                    let sw = super::widgets::text_width(ui, &it.stat, &sf);
                    let sx = r.right() - 10.0 - sw;
                    ui.painter().text(
                        pos2(sx, r.center().y),
                        Align2::LEFT_CENTER,
                        &it.stat,
                        sf,
                        style::DIM,
                    );
                    self.icons.paint(
                        ui,
                        if maps { "play" } else { "eye" },
                        Rect::from_center_size(pos2(sx - 10.0, r.center().y), vec2(12.0, 12.0)),
                        style::DIM,
                    );
                    let tx = cover.right() + 10.0;
                    let tw = sx - 22.0 - tx;
                    let (f1, f2) = (font(13.0, Weight::Semibold), font(12.0, Weight::Regular));
                    ui.painter().text(
                        pos2(tx, r.top() + 14.0),
                        Align2::LEFT_CENTER,
                        ellipsize(ui, &it.song, &f1, tw),
                        f1,
                        style::TEXT,
                    );
                    if maps {
                        ui.painter().text(
                            pos2(tx, r.top() + 30.0),
                            Align2::LEFT_CENTER,
                            ellipsize(ui, &it.sub, &f2, tw),
                            f2.clone(),
                            style::DIM,
                        );
                        ui.painter().text(
                            pos2(tx, r.top() + 45.0),
                            Align2::LEFT_CENTER,
                            &it.difficulty,
                            f2,
                            style::FAINT,
                        );
                    } else {
                        // The mapper · the difficulty badge, the mode when not Standard.
                        let badge = difficulty_name(&it.difficulty);
                        let bf = font(11.0, Weight::Bold);
                        let bw = super::widgets::text_width(ui, &badge, &bf) + 10.0;
                        let mapper = if it.sub.is_empty() {
                            String::new()
                        } else {
                            format!("{} · ", it.sub)
                        };
                        let mt = ellipsize(ui, &mapper, &f2, (tw - bw).max(0.0));
                        let mw = super::widgets::text_width(ui, &mt, &f2);
                        ui.painter().text(
                            pos2(tx, r.top() + 30.0),
                            Align2::LEFT_CENTER,
                            &mt,
                            f2.clone(),
                            style::DIM,
                        );
                        let br = Rect::from_min_size(
                            pos2(tx + mw, r.top() + 30.0 - 8.0),
                            vec2(bw, 16.0),
                        );
                        ui.painter()
                            .rect_filled(br, 5.0, difficulty_color(&it.difficulty));
                        ui.painter().text(
                            br.center(),
                            Align2::CENTER_CENTER,
                            &badge,
                            bf,
                            Color32::WHITE,
                        );
                        if !it.mode.is_empty() && it.mode != "Standard" {
                            ui.painter().text(
                                pos2(br.right() + 6.0, r.top() + 30.0),
                                Align2::LEFT_CENTER,
                                &it.mode,
                                f2.clone(),
                                style::FAINT,
                            );
                        }
                        let line = if it.acc.is_empty() {
                            it.player.clone()
                        } else {
                            format!("{}  {}", it.player, it.acc)
                        };
                        ui.painter().text(
                            pos2(tx, r.top() + 45.0),
                            Align2::LEFT_CENTER,
                            ellipsize(ui, &line, &f2, tw),
                            f2,
                            style::TEXT,
                        );
                    }
                    if resp.clicked() {
                        actions.push(Action::Open {
                            text: it.open.clone(),
                            maps,
                        });
                        self.open_box = false;
                    }
                }
            });
    }

    /// My maps: the folder, the WIP switch, the filter, the cards (120 at first, then "Show more"); a card opens the
    /// map's folder in the preview.
    #[allow(clippy::too_many_arguments)]
    fn my_maps(
        &mut self,
        ctx: &egui::Context,
        left: f32,
        top: f32,
        w: f32,
        bottom: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        use crate::mymaps::Listing;
        actions.push(Action::WantMyMaps);
        let mm = &view.my_maps;
        let h = (bottom - top).max(160.0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        egui::Area::new(Id::unique("my-maps")).fixed_pos(pos2(left, top)).order(egui::Order::Foreground).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            glass(ui, rect, style::RADIUS, style::PANEL);
            ui.painter().text(pos2(rect.left() + 18.0, rect.top() + 24.0), Align2::LEFT_CENTER, if mm.wip { "My maps · CustomWIPLevels" } else { "My maps · CustomLevels" }, font(13.0, Weight::Semibold), style::DIM);
            self.source_switch(ui, rect, true, actions);
            let ry = rect.top() + 56.0;
            // .localWipSwitch: one label, "WIP" then the switch; a click anywhere on it toggles.
            let wf = font(13.0, Weight::Semibold);
            let ww = super::widgets::text_width(ui, "WIP", &wf);
            let pill = Rect::from_min_size(pos2(rect.left() + 12.0, ry - 15.0), vec2(10.0 + ww + 8.0 + 38.0 + 10.0, 30.0));
            let tip = "Your work in progress: CustomWIPLevels instead of CustomLevels";
            let swr = ui.interact(pill, Id::unique("wip-switch"), Sense::CLICK).on_hover_text(tip);
            ui.painter().rect_filled(pill, 10.0, if swr.hovered() { rgba(255, 255, 255, 0.1) } else { rgba(255, 255, 255, 0.06) });
            ui.painter().rect_stroke(pill, 10.0, Stroke::new(1.0, rgba(255, 255, 255, 0.14)), StrokeKind::Inside);
            let wl = ui.painter().text(pos2(pill.left() + 10.0, ry), Align2::LEFT_CENTER, "WIP", wf, style::TEXT);
            let sw = Rect::from_min_size(pos2(wl.right() + 8.0, ry - 11.0), vec2(38.0, 22.0));
            // The switch senses clicks on top of the label: either one toggles.
            let look = super::widgets::switch(ui, sw, Id::unique("wip-switch-look"), mm.wip).on_hover_text(tip);
            super::widgets::probe(ui, || "switch:wip".to_owned(), sw, Some(mm.wip));
            super::widgets::probe(ui, || "label:wip".to_owned(), wl, Some(mm.wip));
            if swr.clicked() || look.clicked() {
                actions.push(Action::MapsWip(!mm.wip));
            }
            let bf = font(12.0, Weight::Semibold);
            let bw = super::widgets::text_width(ui, "Choose folder", &bf) + 24.0;
            let br = Rect::from_min_size(pos2(rect.right() - 18.0 - bw, ry - 14.0), vec2(bw, 28.0));
            if super::widgets::pill(ui, br, Id::unique("maps-pick"), "Choose folder", false, 12.0).on_hover_text("Your Beat Saber folder, Beat Saber_Data, CustomLevels, CustomWIPLevels, any folder of maps, or one map's folder").clicked() {
                actions.push(Action::PickMapsFolder);
            }
            let rr = Rect::from_min_size(pos2(br.left() - 8.0 - 28.0, br.top()), vec2(28.0, 28.0));
            let rresp = ui.interact(rr, Id::unique("maps-refresh"), Sense::CLICK).on_hover_text("Read the folder again");
            ui.painter().rect_filled(rr, 9.0, if rresp.hovered() { rgba(255, 255, 255, 0.12) } else { rgba(255, 255, 255, 0.06) });
            ui.painter().rect_stroke(rr, 9.0, Stroke::new(1.0, rgba(255, 255, 255, 0.14)), StrokeKind::Inside);
            self.icons.paint(ui, "rotate-right", Rect::from_center_size(rr.center(), vec2(14.0, 14.0)), style::TEXT);
            super::widgets::probe(ui, || "button:mapsRefresh".to_owned(), rr, None);
            if rresp.clicked() && mm.folder.is_some() {
                actions.push(Action::MapsRefresh);
            }
            let folder = match &mm.folder {
                Some(f) => format!("{}{f}", if mm.from == "game" { "The game's: " } else { "" }),
                None => "No folder yet".to_owned(),
            };
            let ff = font(12.0, Weight::Regular);
            ui.painter().text(pos2(pill.right() + 14.0, ry), Align2::LEFT_CENTER, ellipsize(ui, &folder, &ff, (rr.left() - 10.0 - pill.right() - 14.0).max(0.0)), ff, style::FAINT);
            let fr = Rect::from_min_size(pos2(rect.left() + 12.0, ry + 20.0), vec2(rect.width() - 24.0, 32.0));
            ui.painter().rect_filled(fr, 10.0, rgba(0, 0, 0, 0.35));
            ui.painter().rect_stroke(fr, 10.0, Stroke::new(1.0, rgba(255, 255, 255, 0.14)), StrokeKind::Inside);
            let edit = egui::TextEdit::singleline(&mut self.maps_filter)
                .id(Id::unique("maps-filter"))
                .frame(egui::Frame::NONE)
                .font(font(13.0, Weight::Regular))
                .text_color(style::TEXT)
                .hint_text(egui::RichText::new("Filter: song, artist, mapper or folder").color(style::FAINT).font(font(13.0, Weight::Regular)))
                .desired_width(fr.width() - 20.0)
                .align(Align2::LEFT_CENTER);
            if ui.put(fr.shrink2(vec2(10.0, 0.0)), edit).changed() {
                self.maps_shown = 120;
            }
            let body = Rect::from_min_max(pos2(rect.left() + 10.0, fr.bottom() + 8.0), pos2(rect.right() - 10.0, rect.bottom() - 8.0));
            let empty = match (&mm.folder, &mm.list) {
                (None, _) => Some("No Beat Saber install found here: choose your Beat Saber folder, Beat Saber_Data, CustomLevels or CustomWIPLevels.".to_owned()),
                (_, None) | (_, Some(Listing::Reading)) => Some("Reading the maps…".to_owned()),
                (_, Some(Listing::Failed(e))) => Some(format!("The folder did not read: {e}")),
                (_, Some(Listing::Ready(c))) if c.is_empty() => Some("No maps in this folder.".to_owned()),
                _ => None,
            };
            if let Some(e) = empty {
                let g = ui.painter().layout(e, font(13.0, Weight::Regular), style::FAINT, body.width() - 16.0);
                ui.painter().galley(pos2(body.left() + 8.0, body.top() + 8.0), g, style::FAINT);
                return;
            }
            let Some(Listing::Ready(cards)) = &mm.list else { return };
            let shown: Vec<&crate::mymaps::MapCard> = cards.iter().filter(|c| crate::mymaps::matches(c, &self.maps_filter)).collect();
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
            egui::ScrollArea::vertical().id_salt("my-maps-list").auto_shrink([false, false]).show(&mut child, |ui| {
                let top = ui.cursor().top();
                let x0 = ui.cursor().left();
                let width = ui.available_width();
                let cols = if ui.ctx().content_rect().width() <= 640.0 { 1 } else { 2 };
                let cw = (width - 8.0 * (cols - 1) as f32) / cols as f32;
                if shown.is_empty() {
                    ui.painter().text(pos2(x0 + 8.0, top + 16.0), Align2::LEFT_CENTER, "No map matches the filter.", font(13.0, Weight::Regular), style::FAINT);
                    ui.allocate_space(vec2(width, 30.0));
                    return;
                }
                let n = shown.len().min(self.maps_shown);
                let clip = ui.clip_rect();
                for (i, c) in shown.iter().take(n).enumerate() {
                    let r = Rect::from_min_size(pos2(x0 + (i % cols) as f32 * (cw + 8.0), top + (i / cols) as f32 * ROW_H), vec2(cw, ROW_H - 6.0));
                    if !clip.intersects(r) {
                        continue;
                    }
                    let resp = ui.interact(r, Id::unique("my-map").with(i), Sense::CLICK).on_hover_text(format!("{} (a right click: add it to a playlist)", c.dir.display()));
                    super::widgets::probe(ui, || format!("mymaps:card:{i}"), r, None);
                    ui.painter().rect_filled(r, 12.0, if resp.hovered() { rgba(255, 255, 255, 0.08) } else { rgba(255, 255, 255, 0.03) });
                    let cover = Rect::from_min_size(pos2(r.left() + 6.0, r.center().y - 22.0), vec2(44.0, 44.0));
                    let tex = match &c.cover {
                        Some(p) => match mm.covers.get(p) {
                            Some(Some(b)) => self.start_cover(&p.display().to_string(), b),
                            Some(None) => None,
                            None => {
                                actions.push(Action::MapCover(p.clone()));
                                None
                            }
                        },
                        None => None,
                    };
                    match tex {
                        Some(t) => {
                            ui.painter().add(egui::epaint::RectShape::filled(cover, 8.0, Color32::WHITE).with_texture(t, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
                        }
                        None => {
                            ui.painter().rect_filled(cover, 8.0, rgba(255, 255, 255, 0.06));
                        }
                    }
                    let (f1, f2) = (font(13.0, Weight::Semibold), font(12.0, Weight::Regular));
                    let age = bsr_shell::mapsfolder::ago(c.modified, now);
                    let aw = super::widgets::text_width(ui, &age, &f2);
                    ui.painter().text(pos2(r.right() - 10.0, r.top() + 14.0), Align2::RIGHT_CENTER, &age, f2.clone(), style::FAINT);
                    let tx = cover.right() + 10.0;
                    let tw = r.right() - 10.0 - tx;
                    let (song, by, badges) = match &c.info {
                        Some(info) => {
                            let song = if info.sub.is_empty() { info.song.clone() } else { format!("{} {}", info.song, info.sub) };
                            let by = [info.artist.as_str(), info.mapper.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                            (song, by, Some(bsr_shell::mapsfolder::badges(info)))
                        }
                        None => (c.folder.clone(), "The Info.dat does not read".to_owned(), None),
                    };
                    ui.painter().text(pos2(tx, r.top() + 14.0), Align2::LEFT_CENTER, ellipsize(ui, &song, &f1, (tw - aw - 8.0).max(0.0)), f1, style::TEXT);
                    ui.painter().text(pos2(tx, r.top() + 30.0), Align2::LEFT_CENTER, ellipsize(ui, &by, &f2, tw), f2.clone(), style::DIM);
                    if let Some(b) = badges {
                        let mut bx = tx;
                        let bf = font(10.0, Weight::Bold);
                        for d in &b.list {
                            let name = difficulty_name(d);
                            let bw = super::widgets::text_width(ui, &name, &bf) + 8.0;
                            if bx + bw > r.right() - 10.0 {
                                break;
                            }
                            let br = Rect::from_min_size(pos2(bx, r.top() + 45.0 - 7.0), vec2(bw, 14.0));
                            ui.painter().rect_filled(br, 4.0, difficulty_color(d));
                            ui.painter().text(br.center(), Align2::CENTER_CENTER, name, bf.clone(), Color32::WHITE);
                            bx = br.right() + 4.0;
                        }
                        if b.others > 0 {
                            ui.painter().text(pos2(bx + 2.0, r.top() + 45.0), Align2::LEFT_CENTER, format!("+{} other set{}", b.others, if b.others == 1 { "" } else { "s" }), font(11.0, Weight::Regular), style::FAINT);
                        }
                    }
                    // A right click: "Add to playlist" with this map.
                    if resp.secondary_clicked() {
                        self.picker = Some((None, Some(c.dir.clone())));
                    }
                    if resp.clicked() {
                        actions.push(Action::OpenMap(c.dir.clone()));
                        self.open_box = false;
                    }
                }
                let mut used = (n.div_ceil(cols)) as f32 * ROW_H;
                if shown.len() > n {
                    let more = Rect::from_min_size(pos2(x0 + width / 2.0 - 60.0, top + used + 4.0), vec2(120.0, 28.0));
                    if super::widgets::pill(ui, more, Id::unique("maps-more"), "Show more", false, 12.0).clicked() {
                        self.maps_shown += 120;
                    }
                    used += 40.0;
                }
                ui.allocate_space(vec2(width, used));
            });
        });
    }
}
