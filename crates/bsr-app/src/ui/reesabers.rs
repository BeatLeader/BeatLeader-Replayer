//! The Sabers tab's ReeSabers inner tab (web/reesabers-ui.js): which setup shows, the viewer's own setup with its stacked
//! groups and their settings (the mod's editor ranges), the presets portal's browser, the profile (saved on the page:
//! the app has no login yet).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bsr_shell::json::{js_number, Json};
use bsr_shell::reesabers::{self as rs, Group, Input, Setup, Source};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::hsv::dropdown;
use super::icons::Icons;
use super::style::{self, font, rgba, Weight};
use super::widgets::{self, hint, pill, range, section, switch, text_width};
use super::Action;
use crate::app::reesabers_app::{Browse, CardView, ReeAction, ReeView, PAGE_SIZE, SORTS};

const SEARCH_DELAY: Duration = Duration::from_millis(350);
/// CameraUtils VisibilityLayer: the layers a visibility override can name.
const LAYERS: [&str; 32] = [
    "Default",
    "TransparentFX",
    "Ignore raycast",
    "Third person",
    "Water",
    "UI",
    "First person",
    "HMD only",
    "Note",
    "Note debris",
    "Avatar",
    "Obstacle",
    "Saber",
    "Neon light",
    "Environment",
    "Grab pass texture",
    "Cut effect particles",
    "Screen displacement",
    "Desktop only",
    "Non-reflected particles",
    "Environment physics",
    "Always visible",
    "Event",
    "Desktop only and reflected",
    "HMD only and reflected",
    "Fix MR alpha",
    "Always visible and reflected",
    "Don't show in external MR camera",
    "Players place",
    "Skybox",
    "MR foreground clip plane",
    "Reserved",
];
const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);

#[derive(Default)]
pub struct ReeUi {
    /// The Sabers tab's inner tab: ReeSabers (else the tab's own rows).
    inner: bool,
    /// The viewer picked the inner tab.
    inner_picked: bool,
    /// The frame the inner tabs last drew.
    inner_frame: Option<u64>,
    /// Browse presets (else My setup).
    browsing: bool,
    /// The list an Add opened the browser for.
    target: Option<&'static str>,
    /// The group whose settings show: (list, index).
    open_group: Option<(&'static str, usize)>,
    search: String,
    /// The search text waiting for its delay.
    search_at: Option<Instant>,
    /// Number fields being typed in: key -> text.
    nums: HashMap<String, String>,
    /// --ui-script `ree:cards`: the pane scrolled to the first cards once they show.
    scroll_cards: bool,
    covers: HashMap<String, Option<egui::TextureHandle>>,
}

/// JS Math.round(v * 100) / 100 as text.
fn two_places(v: f64) -> String {
    js_number((v * 100.0 + 0.5).floor() / 100.0)
}

/// A .settingButton: an optional icon, the text.
fn button(
    ui: &egui::Ui,
    icons: &mut Icons,
    x: f32,
    y: f32,
    icon: Option<&str>,
    label: &str,
    id: &str,
    enabled: bool,
) -> (Rect, bool) {
    let f = font(13.0, Weight::Regular);
    let w = 28.0 + text_width(ui, label, &f) + if icon.is_some() { 21.0 } else { 0.0 };
    let r = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
    let resp = pill(ui, r, Id::unique(("ree-btn", id)), "", false, 13.0);
    let c = if enabled { style::TEXT } else { style::FAINT };
    let tx = r.left()
        + 14.0
        + if let Some(i) = icon {
            icons.paint(
                ui,
                i,
                Rect::from_min_size(pos2(r.left() + 12.0, r.center().y - 7.0), vec2(14.0, 14.0)),
                c,
            );
            21.0
        } else {
            0.0
        };
    ui.painter()
        .text(pos2(tx, r.center().y), Align2::LEFT_CENTER, label, f, c);
    widgets::probe(ui, || format!("ree:{id}"), r, Some(enabled));
    (r, enabled && widgets::activated(&resp))
}

/// A small square icon button (.iconButton.rsIconButton: no fill until hovered, the icon dim, 0.35 when disabled).
fn icon_button(
    ui: &egui::Ui,
    icons: &mut Icons,
    r: Rect,
    icon: &str,
    tip: &str,
    id: &str,
    enabled: bool,
) -> bool {
    icon_button_turned(ui, icons, r, icon, tip, id, enabled, 0.0)
}

/// [`icon_button`] with its icon turned by `angle` radians.
#[allow(clippy::too_many_arguments)]
fn icon_button_turned(
    ui: &egui::Ui,
    icons: &mut Icons,
    r: Rect,
    icon: &str,
    tip: &str,
    id: &str,
    enabled: bool,
    angle: f32,
) -> bool {
    let resp = ui
        .interact(r, Id::unique(("ree-icon", id)), Sense::CLICK)
        .on_hover_text(tip);
    if resp.hovered() && enabled {
        ui.painter().rect_filled(r, 9.0, rgba(255, 255, 255, 0.1));
    }
    let c = if !enabled {
        style::DIM.gamma_multiply(0.35)
    } else if resp.hovered() {
        style::TEXT
    } else {
        style::DIM
    };
    icons.paint_rotated(
        ui,
        icon,
        Rect::from_center_size(r.center(), vec2(13.0, 13.0)),
        c,
        angle,
    );
    widgets::probe(ui, || format!("ree:{id}"), r, Some(enabled));
    enabled && widgets::activated(&resp)
}

/// The part of an image of `size` that fills `r` cropped to its aspect, centred (object-fit: cover).
fn cover_uv(size: [usize; 2], r: Rect) -> Rect {
    let (iw, ih) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let (rw, rh) = (r.width().max(1.0), r.height().max(1.0));
    if iw / ih > rw / rh {
        let u = (rw / rh) * ih / iw;
        Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0))
    } else {
        let v = (rh / rw) * iw / ih;
        Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0))
    }
}

/// A text link (.linkButton): its width and whether it was clicked.
fn link(ui: &egui::Ui, at: egui::Pos2, label: &str, id: &str) -> (f32, bool) {
    let f = font(12.0, Weight::Semibold);
    let w = text_width(ui, label, &f);
    let r = Rect::from_min_size(at, vec2(w, 16.0));
    let resp = ui.interact(r, Id::unique(("ree-link", id)), Sense::CLICK);
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        label,
        f,
        if resp.hovered() {
            style::ACCENT_HOVER
        } else {
            style::ACCENT
        },
    );
    widgets::probe(ui, || format!("ree:{id}"), r, None);
    (w, resp.clicked())
}

fn toggle(
    ui: &egui::Ui,
    y: &mut f32,
    x: f32,
    w: f32,
    label: &str,
    on: bool,
    id: &str,
    tip: &str,
) -> bool {
    let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
    widgets::row(ui, r, label);
    let sr = Rect::from_min_size(
        pos2(r.right() - 48.0, r.center().y - 12.0),
        vec2(38.0, 24.0),
    );
    let resp = ui.interact(r, Id::unique(("ree-toggle-row", id)), Sense::CLICK);
    let resp = if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    };
    let sw = switch(ui, sr, Id::unique(("ree-toggle", id)), on);
    widgets::probe(ui, || format!("ree:switch:{id}"), sr, Some(on));
    *y += 34.0;
    resp.clicked() || sw.clicked()
}

impl ReeUi {
    /// --ui-script's `ree:` actions: inner:settings, inner:reesabers, browse, cards, setup, group:<list>:<index> (these
    /// open the ReeSabers inner tab).
    pub fn script(&mut self, arg: &str) {
        let parts = arg.split(':').collect::<Vec<_>>();
        if let ["inner", which] = parts.as_slice() {
            self.inner = *which == "reesabers";
            self.inner_picked = true;
            return;
        }
        match parts.as_slice() {
            ["browse"] => self.browsing = true,
            ["cards"] => {
                self.browsing = true;
                self.scroll_cards = true;
            }
            ["setup"] => self.browsing = false,
            ["group", list, i] => {
                self.browsing = false;
                self.open_group = rs::list_of(list)
                    .zip(i.parse().ok())
                    .map(|(l, i)| (l.key, i));
            }
            _ => return,
        }
        self.inner = true;
    }

    /// The Sabers tab's inner tabs (web/reesabers-ui.js showSub), drawn at `y`; true while ReeSabers shows. Until the
    /// viewer picks one, a link or the player's drawn setup opens ReeSabers, but not while the pane shows.
    pub fn inner_tabs(&mut self, ui: &egui::Ui, y: &mut f32, left: f32, v: &ReeView) -> bool {
        let frame = ui.ctx().cumulative_frame_nr();
        let showing = self.inner_frame.is_some_and(|f| f + 1 >= frame);
        self.inner_frame = Some(frame);
        if !self.inner_picked && !showing && (v.link.is_some() || v.player_drawn) {
            self.inner = true;
        }
        let (r, c) = widgets::segmented(
            ui,
            pos2(left + 10.0, *y),
            Id::unique("sabers-inner"),
            &["Saber settings", "ReeSabers"],
            usize::from(self.inner),
            true,
            12.0,
        );
        if let Some(i) = c {
            self.inner_picked = true;
            if self.inner != (i == 1) {
                self.inner = i == 1;
                ui.scroll_to_rect(r, Some(egui::Align::TOP));
            }
        }
        *y = r.bottom() + 2.0;
        self.inner
    }

    /// A cover's texture (at most 512 px on its longer side, for the cards) and its size.
    fn cover(
        &mut self,
        ctx: &egui::Context,
        url: &str,
        bytes: &[u8],
    ) -> Option<(egui::TextureId, [usize; 2])> {
        if let Some(t) = self.covers.get(url) {
            return t.as_ref().map(|t| (t.id(), t.size()));
        }
        let tex = image::load_from_memory(bytes).ok().map(|img| {
            let img = img.thumbnail(512, 512).to_rgba8();
            ctx.load_texture(
                format!("ree-cover-{url}"),
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let out = tex.as_ref().map(|t| (t.id(), t.size()));
        self.covers.insert(url.to_owned(), tex);
        out
    }

    /// A cover cropped to `r` (object-fit: cover) with its corners rounded, or the wand (`wand` px) on a plain tile.
    #[allow(clippy::too_many_arguments)]
    fn paint_cover(
        &mut self,
        ui: &egui::Ui,
        icons: &mut Icons,
        r: Rect,
        corners: egui::CornerRadius,
        wand: f32,
        cover: Option<&(String, Option<std::sync::Arc<Vec<u8>>>)>,
    ) {
        let tex = cover
            .and_then(|(u, b)| b.as_ref().map(|b| (u.clone(), b.clone())))
            .and_then(|(u, b)| self.cover(ui.ctx(), &u, &b));
        match tex {
            Some((t, size)) => {
                ui.painter().add(
                    egui::epaint::RectShape::filled(r, corners, Color32::WHITE)
                        .with_texture(t, cover_uv(size, r)),
                );
            }
            None => {
                ui.painter()
                    .rect_filled(r, corners, rgba(255, 255, 255, 0.06));
                icons.paint(
                    ui,
                    "wand-sparkles",
                    Rect::from_center_size(r.center(), vec2(wand, wand)),
                    style::FAINT,
                );
            }
        }
    }

    /// The Sabers tab's ReeSabers inner tab.
    #[allow(clippy::too_many_arguments)]
    pub fn tab(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        left: f32,
        width: f32,
        v: &ReeView,
        actions: &mut Vec<Action>,
    ) {
        let x = left + 10.0;
        let w = width - 20.0;
        *y += 6.0;
        if !v.available {
            let h = hint(
                ui,
                pos2(x, *y),
                w,
                "ReeSabers isn't available in this build.",
                style::FAINT,
            );
            widgets::probe(
                ui,
                || "ree:unavailable".into(),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                None,
            );
            *y += h + 8.0;
            return;
        }
        let h = hint(ui, pos2(x, *y), w, &v.status, style::DIM);
        widgets::probe(
            ui,
            || {
                format!(
                    "ree:status:{}",
                    v.status.chars().take(80).collect::<String>()
                )
            },
            Rect::from_min_size(pos2(x, *y), vec2(w, h)),
            None,
        );
        *y += h + 4.0;
        if !v.error.is_empty() {
            let h = hint(ui, pos2(x, *y), w, &v.error, ERROR);
            widgets::probe(
                ui,
                || format!("ree:error:{}", v.error.chars().take(80).collect::<String>()),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                Some(true),
            );
            *y += h + 4.0;
        }
        if !v.note.is_empty() {
            *y += hint(ui, pos2(x, *y), w, &v.note, style::FAINT) + 4.0;
        }
        // Show: whose setup shows; a link sets it.
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        widgets::row(ui, r, "Show");
        let _ = ui
            .interact(r, Id::unique("ree-show-row"), Sense::hover())
            .on_hover_text(
                "Whose ReeSabers setup shows: the replay player's (else yours), yours, or none.",
            );
        let labels: Vec<&str> = rs::SOURCES.iter().map(|(_, l)| *l).collect();
        let chosen = rs::SOURCES
            .iter()
            .position(|(s, _)| *s == v.source)
            .unwrap_or(0);
        let seg_w = labels
            .iter()
            .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
            .sum::<f32>()
            + 6.0;
        let sr = Rect::from_min_size(
            pos2(r.right() - 10.0 - seg_w, r.center().y - 14.0),
            vec2(seg_w, 28.0),
        );
        // a link locks it: its buttons disabled at 0.55 opacity (.rsSegmented button:disabled)
        let locked = v.link.is_some();
        let c = ui
            .scope(|ui| {
                if locked {
                    ui.multiply_opacity(0.55);
                }
                widgets::segmented(
                    ui,
                    sr.min,
                    Id::unique("ree-source"),
                    &labels,
                    chosen,
                    false,
                    12.0,
                )
                .1
            })
            .inner;
        widgets::probe(
            ui,
            || format!("ree:show:{}", v.source.key()),
            sr,
            Some(!locked),
        );
        if let (false, Some(i)) = (locked, c) {
            actions.push(Action::Ree(ReeAction::Source(rs::SOURCES[i].0)));
        }
        *y += 38.0;
        if let Some((text, keep)) = &v.link {
            let t = format!("This link sets it ({text}).");
            let h = hint(ui, pos2(x, *y), w, &t, style::FAINT);
            *y += h + 2.0;
            if *keep && link(ui, pos2(x, *y), "Keep it as mine", "keepLink").1 {
                actions.push(Action::Ree(ReeAction::KeepLink));
            }
            if *keep {
                *y += 20.0;
            }
        }
        if !v.player_line.is_empty() {
            *y += hint(ui, pos2(x, *y), w, &v.player_line, style::FAINT) + 2.0;
            if v.player_copy {
                if link(ui, pos2(x, *y), "Copy to mine", "copyPlayer").1 {
                    actions.push(Action::Ree(ReeAction::CopyPlayer));
                }
                *y += 20.0;
            }
        }
        *y += 4.0;
        let (_, c) = widgets::segmented(
            ui,
            pos2(x, *y),
            Id::unique("ree-views"),
            &["My setup", "Browse presets"],
            usize::from(self.browsing),
            false,
            12.0,
        );
        if let Some(i) = c {
            self.browsing = i == 1;
            self.target = None;
        }
        *y += 38.0;
        if self.browsing {
            self.browser(ui, icons, open, y, x, w, v, actions);
        } else {
            self.setup(ui, icons, open, y, x, w, v, actions);
        }
        // The profile: the page's own save, logged in there.
        *y += 10.0;
        section(ui, pos2(x, *y), "BeatLeader profile");
        *y += 22.0;
        *y += hint(ui, pos2(x, *y), w, "The app has no login yet: Save to my profile opens the page with your setup, where your BeatLeader login keeps it. Supporters' saved setups show on their replays.", style::FAINT) + 6.0;
        if button(
            ui,
            icons,
            x,
            *y,
            Some("file-export"),
            "Save to my profile",
            "saveOnWeb",
            !v.mine.is_empty(),
        )
        .1
        {
            actions.push(Action::Ree(ReeAction::SaveOnWeb));
        }
        *y += 38.0;
        if let Some((text, error)) = &v.message {
            let h = hint(
                ui,
                pos2(x, *y),
                w,
                text,
                if *error { ERROR } else { style::DIM },
            );
            widgets::probe(
                ui,
                || "ree:message".into(),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                Some(*error),
            );
            *y += h + 6.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn setup(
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
        if let Some((text, show)) = &v.mine_note {
            *y += hint(ui, pos2(x, *y), w, text, style::FAINT) + 2.0;
            if *show {
                if link(ui, pos2(x, *y), "Show mine", "showMine").1 {
                    actions.push(Action::Ree(ReeAction::Source(Source::Mine)));
                }
                *y += 20.0;
            }
        }
        for cat in rs::CATEGORIES.iter() {
            *y += 6.0;
            let f = font(13.0, Weight::Semibold);
            ui.painter().text(
                pos2(x, *y),
                Align2::LEFT_TOP,
                cat.name,
                f.clone(),
                if cat.drawn { style::TEXT } else { style::DIM },
            );
            let nw = text_width(ui, cat.name, &f);
            let head = Rect::from_min_size(pos2(x, *y), vec2(nw, 18.0));
            if !cat.drawn {
                let bf = font(10.5, Weight::Semibold);
                let bw = text_width(ui, "not drawn", &bf) + 12.0;
                let br = Rect::from_min_size(pos2(x + nw + 8.0, *y + 1.0), vec2(bw, 16.0));
                ui.painter().rect_filled(br, 8.0, rgba(255, 255, 255, 0.08));
                ui.painter().text(
                    br.center(),
                    Align2::CENTER_CENTER,
                    "not drawn",
                    bf,
                    style::DIM,
                );
                let _ = ui
                    .interact(br, Id::unique(("ree-badge", cat.id)), Sense::hover())
                    .on_hover_text(format!(
                        "Kept in the setup and saved with it. {}",
                        cat.note.unwrap_or("")
                    ));
            } else if let Some(n) = cat.note {
                let _ = ui
                    .interact(head, Id::unique(("ree-cat", cat.id)), Sense::hover())
                    .on_hover_text(n);
            }
            *y += 24.0;
            for key in cat.lists {
                self.list(ui, icons, open, y, x, w, v, key, actions);
            }
        }
        *y += 6.0;
        let (r, copy) = button(
            ui,
            icons,
            x,
            *y,
            Some("link"),
            "Copy link",
            "copyLink",
            true,
        );
        if copy {
            actions.push(Action::Ree(ReeAction::CopyLink));
        }
        if button(
            ui,
            icons,
            r.right() + 6.0,
            *y,
            Some("trash-can"),
            "Clear",
            "clear",
            !v.mine.is_empty(),
        )
        .1
        {
            self.open_group = None;
            actions.push(Action::Ree(ReeAction::Mine(Setup::default())));
        }
        *y += 38.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn list(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        key: &'static str,
        actions: &mut Vec<Action>,
    ) {
        let list = rs::list_of(key).unwrap();
        let groups = v.mine.list(key);
        let full = groups.len() >= rs::MAX_GROUPS;
        ui.painter().text(
            pos2(x + 8.0, *y + 9.0),
            Align2::LEFT_CENTER,
            list.name,
            font(12.5, Weight::Regular),
            style::DIM,
        );
        let f = font(12.0, Weight::Semibold);
        let aw = text_width(ui, "Add", &f) + 26.0;
        let ar = Rect::from_min_size(pos2(x + w - aw, *y), vec2(aw, 18.0));
        let resp = ui
            .interact(ar, Id::unique(("ree-add", key)), Sense::CLICK)
            .on_hover_text(if full {
                format!("At most {} groups", rs::MAX_GROUPS)
            } else {
                "Add a preset from the portal".to_owned()
            });
        let c = if full {
            style::FAINT
        } else if resp.hovered() {
            style::ACCENT_HOVER
        } else {
            style::ACCENT
        };
        icons.paint(
            ui,
            "plus",
            Rect::from_min_size(pos2(ar.left(), ar.center().y - 6.0), vec2(12.0, 12.0)),
            c,
        );
        ui.painter().text(
            pos2(ar.left() + 16.0, ar.center().y),
            Align2::LEFT_CENTER,
            "Add",
            f,
            c,
        );
        widgets::probe(ui, || format!("ree:add:{key}"), ar, Some(!full));
        if !full && resp.clicked() {
            let cat = rs::category_of(list.category).unwrap();
            self.browsing = true;
            self.target = Some(key);
            actions.push(Action::Ree(ReeAction::Browse(Browse {
                parts: cat.part,
                page: 1,
                ..v.browse.clone()
            })));
        }
        *y += 22.0;
        if groups.is_empty() {
            ui.painter().text(
                pos2(x + 8.0, *y + 8.0),
                Align2::LEFT_CENTER,
                "Empty",
                font(11.5, Weight::Regular),
                style::FAINT,
            );
            *y += 20.0;
        }
        for i in 0..groups.len() {
            self.group(ui, icons, open, y, x, w, v, key, i, actions);
        }
        *y += 4.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn group(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        key: &'static str,
        i: usize,
        actions: &mut Vec<Action>,
    ) {
        let g = &v.mine.list(key)[i];
        let p = v.record(g.preset_id);
        let file = p.and_then(|p| p.files.iter().find(|f| f.id == g.file_id));
        let is_open = self.open_group == Some((key, i));
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 40.0));
        ui.painter().rect_filled(
            r,
            8.0,
            if is_open {
                rgba(255, 255, 255, 0.07)
            } else {
                rgba(255, 255, 255, 0.03)
            },
        );
        self.paint_cover(
            ui,
            icons,
            Rect::from_min_size(pos2(r.left() + 5.0, r.top() + 5.0), vec2(30.0, 30.0)),
            egui::CornerRadius::same(7),
            14.0,
            p.and_then(|p| p.cover.as_ref()),
        );
        let name = p.map_or_else(
            || format!("Preset {}", js_number(g.preset_id)),
            |p| p.name.clone(),
        );
        let sub = if v.missing.contains(&g.preset_id) {
            "Not on the portal any more".to_owned()
        } else {
            let mut parts = vec![file.map_or_else(
                || format!("file {}", js_number(g.file_id)),
                |f| f.name.clone(),
            )];
            if let Some(a) = p.map(|p| p.author.clone()).filter(|a| !a.is_empty()) {
                parts.push(format!("by {a}"));
            }
            parts.join(" · ")
        };
        let tw = w - 45.0 - 3.0 * 32.0;
        let nf = font(13.0, Weight::Regular);
        let sf = font(11.0, Weight::Regular);
        ui.painter().text(
            pos2(r.left() + 42.0, r.top() + 13.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &name, &nf, tw),
            nf,
            style::TEXT,
        );
        ui.painter().text(
            pos2(r.left() + 42.0, r.top() + 29.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &sub, &sf, tw),
            sf,
            style::FAINT,
        );
        widgets::probe(ui, || format!("ree:group:{key}:{i}"), r, Some(is_open));
        let b = |k: usize| {
            Rect::from_min_size(
                pos2(r.right() - 32.0 * (3 - k) as f32, r.top() + 6.0),
                vec2(28.0, 28.0),
            )
        };
        let edit = |f: &dyn Fn(&mut Vec<Group>)| {
            let mut next = v.mine.clone();
            if let Some(l) = rs::list_index(key) {
                f(&mut next.lists[l]);
            }
            ReeAction::Mine(next)
        };
        if icon_button(
            ui,
            icons,
            b(0),
            "arrow-up",
            "Move up (groups draw in this order)",
            &format!("up:{key}:{i}"),
            i > 0,
        ) {
            self.open_group = None;
            actions.push(Action::Ree(edit(&|l| {
                let g = l.remove(i);
                l.insert(i - 1, g);
            })));
        }
        if icon_button(
            ui,
            icons,
            b(1),
            "gear",
            if is_open { "Hide settings" } else { "Settings" },
            &format!("settings:{key}:{i}"),
            true,
        ) {
            self.open_group = if is_open { None } else { Some((key, i)) };
        }
        if icon_button(
            ui,
            icons,
            b(2),
            "xmark",
            "Remove",
            &format!("remove:{key}:{i}"),
            true,
        ) {
            self.open_group = None;
            actions.push(Action::Ree(edit(&|l| {
                l.remove(i);
            })));
        }
        *y += 44.0;
        if is_open {
            self.settings(ui, icons, open, y, x + 8.0, w - 8.0, v, key, i, actions);
        }
    }

    /// The group's settings; each edit lands in the stored setup at once.
    #[allow(clippy::too_many_arguments)]
    fn settings(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        key: &'static str,
        i: usize,
        actions: &mut Vec<Action>,
    ) {
        let g = v.mine.list(key)[i].clone();
        let write = |f: &dyn Fn(&mut Group)| {
            let mut next = v.mine.clone();
            if let Some(g) = rs::list_index(key).and_then(|l| next.lists[l].get_mut(i)) {
                f(g);
            }
            Action::Ree(ReeAction::Mine(next))
        };
        let sel_w = (w * 0.5).min(220.0);
        let select_row = |ui: &egui::Ui,
                          open: &mut Option<String>,
                          y: &mut f32,
                          label: &str,
                          tip: &str,
                          id: &str,
                          options: &[String],
                          current: usize|
         -> Option<usize> {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
            widgets::row(ui, r, label);
            if !tip.is_empty() {
                let _ = ui
                    .interact(
                        Rect::from_min_size(r.min, vec2(w - sel_w - 14.0, 32.0)),
                        Id::unique(("ree-row-tip", id)),
                        Sense::hover(),
                    )
                    .on_hover_text(tip);
            }
            let sr = Rect::from_min_size(
                pos2(r.right() - 10.0 - sel_w, r.center().y - 13.0),
                vec2(sel_w, 26.0),
            );
            *y += 34.0;
            dropdown(
                open,
                ui,
                sr,
                &format!("ree:{id}"),
                options,
                Some(current),
                true,
            )
        };
        let sub = |ui: &egui::Ui, y: &mut f32, t: &str| {
            *y += 4.0;
            ui.painter().text(
                pos2(x + 2.0, *y),
                Align2::LEFT_TOP,
                t,
                font(11.5, Weight::Semibold),
                style::DIM,
            );
            *y += 18.0;
        };
        let id = |k: &str| format!("{key}:{i}:{k}");
        // The preset's other files a list takes.
        let files: Vec<&crate::app::reesabers_app::FileView> = v
            .record(g.preset_id)
            .map(|p| {
                let cat = rs::list_of(key).map(rs::List::category);
                p.files
                    .iter()
                    .filter(|f| {
                        cat.is_some_and(|c| f.root_type.is_some_and(|r| c.roots.contains(&r)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if files.len() > 1 {
            let options: Vec<String> = files
                .iter()
                .map(|f| {
                    format!(
                        "{} ({})",
                        f.name,
                        f.root_type
                            .and_then(|r| rs::ROOT_NAMES.get(r as usize))
                            .copied()
                            .unwrap_or("?")
                    )
                })
                .collect();
            let cur = files.iter().position(|f| f.id == g.file_id).unwrap_or(0);
            if let Some(k) = select_row(
                ui,
                open,
                y,
                "File",
                "Which of the preset's files this group uses.",
                &id("file"),
                &options,
                cur,
            ) {
                let fid = files[k].id;
                actions.push(write(&|g| g.file_id = fid));
            }
        }
        sub(ui, y, "Color");
        let types: Vec<String> = rs::COLOR_TYPES.iter().map(|t| (*t).to_owned()).collect();
        if let Some(k) = select_row(
            ui,
            open,
            y,
            "Color mode",
            "Original keeps the preset's colors; Notes color takes the notes' colors.",
            &id("type"),
            &types,
            g.color.kind as usize,
        ) {
            actions.push(write(&|g| g.color.kind = k as u8));
        }
        for spec in rs::COLOR_INPUTS
            .iter()
            .filter(|s| s.types.is_none_or(|t| t.contains(&g.color.kind)))
        {
            let value = match spec.key {
                "fakeGlowMultiplier" => g.color.fake_glow_multiplier,
                "hue" => g.color.hue,
                "saturation" => g.color.saturation,
                "value" => g.color.value,
                _ => g.color.hue_shift_per_second,
            };
            if let Some(nv) = self.number(ui, y, x, w, spec, value, &id(spec.key)) {
                let k = spec.key;
                actions.push(write(&|g| match k {
                    "fakeGlowMultiplier" => g.color.fake_glow_multiplier = nv,
                    "hue" => g.color.hue = nv,
                    "saturation" => g.color.saturation = nv,
                    "value" => g.color.value = nv,
                    _ => g.color.hue_shift_per_second = nv,
                }));
            }
        }
        if g.color.kind == rs::NOTES_COLOR {
            let sources: Vec<String> = rs::COLOR_SOURCES.iter().map(|t| (*t).to_owned()).collect();
            if let Some(k) = select_row(
                ui,
                open,
                y,
                "Color from",
                "Which hand's notes color the group takes.",
                &id("source"),
                &sources,
                g.color.color_source as usize,
            ) {
                actions.push(write(&|g| g.color.color_source = k as u8));
            }
        }
        sub(ui, y, "Tweaks");
        for (k, spec) in rs::TWEAK_INPUTS.iter().enumerate() {
            if let Some(nv) = self.number(ui, y, x, w, spec, g.tweaks.0[k], &id(spec.key)) {
                actions.push(write(&|g| g.tweaks.0[k] = nv));
            }
        }
        if toggle(ui, y, x, w, "Ignore smoothing", g.ignore_smoothing, &id("smoothing"), "In the game the group follows the hand without the mod's saber smoothing. The viewer has no smoothing, so it changes nothing here.") {
            let on = !g.ignore_smoothing;
            actions.push(write(&|g| g.ignore_smoothing = on));
        }
        sub(ui, y, "Visibility");
        let modes = vec!["Simple".to_owned(), "Advanced".to_owned()];
        if let Some(k) = select_row(
            ui,
            open,
            y,
            "Mode",
            "Simple: where the group shows; Advanced: the one Unity layer it is drawn on.",
            &id("mode"),
            &modes,
            g.visibility.mode as usize,
        ) {
            actions.push(write(&|g| g.visibility.mode = k as u8));
        }
        if g.visibility.mode == 1 {
            let layers: Vec<String> = std::iter::once("Saber (default)".to_owned())
                .chain(LAYERS.iter().enumerate().map(|(n, l)| format!("{n} {l}")))
                .collect();
            let cur = g.visibility.layer_override.map_or(0, |l| l as usize + 1);
            if let Some(k) = select_row(
                ui,
                open,
                y,
                "Layer",
                "The layer the group is drawn on.",
                &id("layer"),
                &layers,
                cur,
            ) {
                actions.push(write(&|g| {
                    g.visibility.layer_override = if k == 0 { None } else { Some((k - 1) as u8) }
                }));
            }
        }
        for (flag, label) in rs::VISIBILITY_FLAGS {
            // hmd / desktop / reflections pick the layer in Simple mode only
            if g.visibility.mode == 1 && ["hmd", "desktop", "reflections"].contains(&flag) {
                continue;
            }
            let on = match flag {
                "hmd" => g.visibility.hmd,
                "desktop" => g.visibility.desktop,
                "reflections" => g.visibility.reflections,
                "inGame" => g.visibility.in_game,
                "inMenu" => g.visibility.in_menu,
                "inVR" => g.visibility.in_vr,
                _ => g.visibility.in_fpfc,
            };
            if toggle(ui, y, x, w, label, on, &id(flag), "") {
                actions.push(write(&|g| {
                    let v = &mut g.visibility;
                    let slot = match flag {
                        "hmd" => &mut v.hmd,
                        "desktop" => &mut v.desktop,
                        "reflections" => &mut v.reflections,
                        "inGame" => &mut v.in_game,
                        "inMenu" => &mut v.in_menu,
                        "inVR" => &mut v.in_vr,
                        _ => &mut v.in_fpfc,
                    };
                    *slot = !on;
                }));
            }
        }
        *y += 4.0;
        let (r, reset) = button(
            ui,
            icons,
            x,
            *y,
            Some("rotate-right"),
            "Reset settings",
            &id("reset"),
            true,
        );
        if reset {
            let (p, f) = (g.preset_id, g.file_id);
            if let Some(fresh) = Group::new(&Json::Num(p), &Json::Num(f)) {
                actions.push(write(&|g| *g = fresh.clone()));
            }
        }
        // the categories with a list per hand
        let list = rs::list_of(key).unwrap();
        let cat = list.category();
        if cat.lists.len() == 2 && ["sabers", "notes", "controllers", "menu"].contains(&cat.id) {
            let other = cat.lists.iter().copied().find(|k| *k != key).unwrap();
            let room = v.mine.list(other).len() < rs::MAX_GROUPS;
            let (br, copy) = button(
                ui,
                icons,
                r.right() + 6.0,
                *y,
                Some("copy"),
                "Copy to the other hand",
                &id("mirror"),
                room,
            );
            let _ = ui
                .interact(br, Id::unique(("ree-mirror-tip", key, i)), Sense::hover())
                .on_hover_text(if room {
                    "Put this group on the other hand too.".to_owned()
                } else {
                    format!(
                        "{} already has {} groups.",
                        rs::list_of(other).unwrap().name,
                        rs::MAX_GROUPS
                    )
                });
            if copy {
                let mut next = v.mine.clone();
                if let Some(o) = rs::list_index(other) {
                    next.lists[o].push(g.clone());
                }
                actions.push(Action::Ree(ReeAction::Mine(next)));
            }
        }
        *y += 40.0;
    }

    /// A slider over the mod's slider range and a typed value over its field range (`percent`: value x 100); a value
    /// outside the slider's range widens the slider to it.
    #[allow(clippy::too_many_arguments)]
    fn number(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        spec: &Input,
        value: f64,
        id: &str,
    ) -> Option<f64> {
        let k = if spec.percent { 100.0 } else { 1.0 };
        let [lo, hi] = spec.field;
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
        widgets::row(ui, r, spec.label);
        *y += 34.0;
        let fw = 58.0;
        let unit = if spec.percent { 14.0 } else { 0.0 };
        let fr = Rect::from_min_size(
            pos2(r.right() - 10.0 - unit - fw, r.center().y - 12.0),
            vec2(fw, 24.0),
        );
        let sw = (w * 0.42).min(200.0);
        let sr = Rect::from_min_size(
            pos2(fr.left() - 10.0 - sw, r.center().y - 12.0),
            vec2(sw, 24.0),
        );
        let (smin, smax) = (spec.slider[0].min(value) * k, spec.slider[1].max(value) * k);
        let step = if spec.percent { 1.0 } else { 0.01 };
        widgets::probe(ui, || format!("ree:range:{id}"), sr, None);
        let mut out = range(
            ui,
            sr,
            Id::unique(("ree-range", id)),
            value * k,
            smin,
            smax,
            step,
        )
        .map(|nv| (nv / k).clamp(lo, hi));
        let fid = Id::unique(("ree-num", id));
        let shown = if spec.percent {
            js_number((value * k + 0.5).floor())
        } else {
            two_places(value)
        };
        let focused = ui.memory(|m| m.has_focus(fid));
        let mut text = if focused {
            self.nums.get(id).cloned().unwrap_or_else(|| shown.clone())
        } else {
            shown
        };
        let te = egui::TextEdit::singleline(&mut text)
            .id(fid)
            .font(font(12.5, Weight::Regular))
            .text_color(style::TEXT)
            .margin(vec2(6.0, 4.0))
            .align(Align2::RIGHT_CENTER);
        let resp = ui.put(fr, te);
        widgets::probe(ui, || format!("ree:number:{id}"), fr, None);
        self.nums.insert(id.to_owned(), text.clone());
        if resp.lost_focus() {
            self.nums.remove(id);
            let n = bsr_shell::hsvedit::to_number(Some(&Json::Str(text)));
            if n.is_finite() {
                let nv = (n / k).clamp(lo, hi);
                if nv != value {
                    out = Some(nv);
                }
            }
        }
        if spec.percent {
            ui.painter().text(
                pos2(r.right() - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                "%",
                font(12.0, Weight::Regular),
                style::DIM,
            );
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn browser(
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
        if let Some(t) = self.target {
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
                self.target = None;
                actions.push(Action::Ree(ReeAction::Browse(Browse {
                    parts: 0,
                    page: 1,
                    ..b.clone()
                })));
            }
            *y += 22.0;
        }
        // search, sort, order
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
            self.search_at = Some(Instant::now() + SEARCH_DELAY);
        }
        if let Some(at) = self.search_at {
            if Instant::now() >= at {
                self.search_at = None;
                actions.push(Action::Ree(ReeAction::Browse(Browse {
                    search: self.search.clone(),
                    page: 1,
                    ..b.clone()
                })));
            } else {
                ui.ctx().request_repaint_after(at - Instant::now());
            }
        }
        let names: Vec<String> = SORTS.iter().map(|(_, n)| (*n).to_owned()).collect();
        let cur = SORTS.iter().position(|(k, _)| *k == b.sort).unwrap_or(0);
        let dr = Rect::from_min_size(pos2(sr.right() + 6.0, *y + 1.0), vec2(sort_w, 26.0));
        if let Some(k) = dropdown(open, ui, dr, "ree:sort", &names, Some(cur), true) {
            actions.push(Action::Ree(ReeAction::Browse(Browse {
                sort: SORTS[k].0,
                page: 1,
                ..b.clone()
            })));
        }
        // the arrow up, turned down for descending
        let or = Rect::from_min_size(pos2(dr.right() + 6.0, *y), vec2(order_w, 28.0));
        let tip = if b.desc {
            "Descending (click for ascending)"
        } else {
            "Ascending (click for descending)"
        };
        let turn = if b.desc { std::f32::consts::PI } else { 0.0 };
        if icon_button_turned(ui, icons, or, "arrow-up", tip, "order", true, turn) {
            actions.push(Action::Ree(ReeAction::Browse(Browse {
                desc: !b.desc,
                page: 1,
                ..b.clone()
            })));
        }
        *y += 36.0;
        // part and tag chips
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
        // .rsGrid: two columns (one at most 520 px wide), each row as tall as its tallest card; half opacity and inert
        // while the next page loads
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
                if std::mem::take(&mut self.scroll_cards) {
                    ui.scroll_to_rect(
                        Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                        Some(egui::Align::TOP),
                    );
                }
                *y += h + CARD_GAP;
            }
        });
        // the pager, centred
        let pages = ((v.total + PAGE_SIZE - 1) / PAGE_SIZE).max(1);
        let label = format!("Page {} of {pages}", b.page);
        let lf = font(12.0, Weight::Regular);
        let lw = text_width(ui, &label, &lf);
        let left = x + (w - (32.0 + 8.0 + lw + 8.0 + 32.0)) / 2.0;
        let pr = Rect::from_min_size(pos2(left, *y), vec2(32.0, 32.0));
        if icon_button(
            ui,
            icons,
            pr,
            "arrow-left",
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
            "arrow-right",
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

    /// A card's file rows (those the Add's list takes) and its height at `cw` wide.
    fn card_layout<'c>(&self, ui: &egui::Ui, card: &'c CardView, cw: f32) -> CardLayout<'c> {
        let mut rows = Vec::new();
        let mut height = cw * 9.0 / 16.0 + CARD_PAD_TOP + NAME_H + 3.0 + SUB_H + CARD_PAD_BOTTOM;
        for f in card.files.iter().filter(|f| {
            self.target.is_none_or(|t| {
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
                if let Some(t) = self.target {
                    buttons.push(("Add", vec![t]));
                } else if c.lists.len() == 2 {
                    buttons.push(("Left", vec![c.lists[0]]));
                    buttons.push(("Right", vec![c.lists[1]]));
                    buttons.push(("Both", c.lists.to_vec()));
                } else {
                    buttons.push(("Add", c.lists.to_vec()));
                }
            }
            // the kind's badge beside the name; without a kind, "unknown kind" where the buttons go
            let kind = match (cat, f.root_type) {
                (Some(_), Some(t)) => rs::ROOT_NAMES.get(t as usize).copied(),
                _ => None,
            };
            // .rsFile is a wrapping flex row (gap 4): the name at its own width (at most the row's), the kind's badge,
            // then the buttons as one item; an item that doesn't fit starts the next line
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

    /// .rsCard: the cover (16:9), the name, "by <owner> · <parts>", a row per file with its Left / Right / Both or Add.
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
            // the buttons at the right end of their line (margin-left: auto)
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
                        if self.target.is_some() {
                            self.browsing = false;
                            self.target = None;
                        }
                    }
                }
            }
            // the kind: on the name's line it follows the name, which grows to push it right (against the buttons when
            // they share the line); on a later line it starts the line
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
/// A file row's line: its buttons' height.
const FILE_LINE: f32 = 22.0;

struct FileRow<'c> {
    file: &'c crate::app::reesabers_app::FileView,
    buttons: Vec<(&'static str, Vec<&'static str>)>,
    kind: Option<&'static str>,
    /// The lines (0: the name's) of the kind's badge and of the buttons (or "unknown kind"), and the buttons' width.
    badge_line: Option<usize>,
    group_line: usize,
    group_w: f32,
}

struct CardLayout<'c> {
    rows: Vec<FileRow<'c>>,
    height: f32,
}
