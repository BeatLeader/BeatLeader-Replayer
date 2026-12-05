use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::style::{self, font, rgba, Weight};
use super::widgets::{glass, text_width};
use super::{Action, Icon, Ui, View};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cards {
    pub song: Option<Card>,
    pub player: Option<Card>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Text(String),
    Flag(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapType {
    pub name: String,
    pub tip: String,
    pub fg: Color32,
    pub bg: Color32,
    pub icon: &'static str,
}

macro_rules! svg_table {
    () => {
        include!(concat!(env!("OUT_DIR"), "/svg_icons.rs"))
    };
}
const SVG_ICONS: &[(&str, u32, u32, &[u8])] = &svg_table!();
const BEATSAVER_LOGO: &[u8] = include_bytes!("../../../../web/assets/logos/beatsaver.png");
const LOGO_PX: u32 = 48;

pub fn svg_texture(ctx: &egui::Context, name: &str, mask: bool) -> Option<egui::TextureHandle> {
    let id = Id::unique(("svg-icon", name, mask));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let (_, w, h, rgba) = SVG_ICONS.iter().find(|i| i.0 == name)?;
    let px: Vec<Color32> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            if mask {
                Color32::from_rgba_premultiplied(p[3], p[3], p[3], p[3])
            } else {
                Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3])
            }
        })
        .collect();
    let tex = ctx.load_texture(
        format!("svg-{name}-{mask}"),
        egui::ColorImage::new([*w as usize, *h as usize], px),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

fn beatsaver_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = Id::unique("beatsaver-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let logo = image::load_from_memory(BEATSAVER_LOGO)
        .ok()?
        .resize(LOGO_PX, LOGO_PX, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let tex = ctx.load_texture(
        "beatsaver-logo",
        egui::ColorImage::from_rgba_unmultiplied(
            [logo.width() as usize, logo.height() as usize],
            logo.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LinkIcon {
    Icon(Icon),
    BeatLeader,
    BeatSaver,
}

impl LinkIcon {
    /// The page's 16 px logos (`contain`) and 1em icons.
    fn width(self) -> f32 {
        match self {
            LinkIcon::Icon(_) => 12.0,
            LinkIcon::BeatLeader | LinkIcon::BeatSaver => 16.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BadgeKind {
    Plain,
    Color(Color32),
    Ranked,
    Warn,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub text: String,
    pub tip: String,
    pub kind: BadgeKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatPart {
    pub label: String,
    pub value: String,
    pub after: bool,
    pub tip: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StatIcon {
    Icon(Icon),
    /// A picture of the build's SVG table.
    Svg(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatLine {
    pub icon: Option<StatIcon>,
    pub parts: Vec<StatPart>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StatClass {
    Plain,
    Pp,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub label: String,
    pub value: String,
    pub class: StatClass,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub icon: LinkIcon,
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub round: bool,
    pub title: String,
    pub title_url: Option<String>,
    pub sub: Vec<Seg>,
    pub types: Vec<MapType>,
    pub badges: Vec<Badge>,
    pub map_stats: Vec<StatLine>,
    pub stats: Vec<Stat>,
    pub lines: Vec<Vec<(String, bool)>>,
    pub links: Vec<Link>,
}

const W: f32 = 340.0;
const PAD: f32 = 14.0;

impl Ui {
    pub(super) fn chip_card(&mut self, which: usize, rect: Rect, r: &egui::Response) {
        self.chip_rects[which] = rect;
        self.places.panels.push(rect);
        if r.clicked() {
            self.card_pinned = Some(which);
        }
    }

    pub(super) fn cards_ui(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let ctx = ui.ctx().clone();
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let over = |r: Rect| r != Rect::NOTHING && pointer.is_some_and(|p| r.contains(p));
        let mut shown = None;
        for which in 0..2 {
            let card = self.card_rects[which];
            let bridge = if card == Rect::NOTHING {
                Rect::NOTHING
            } else {
                Rect::from_min_max(
                    pos2(card.left(), card.bottom()),
                    pos2(card.right(), card.bottom() + 18.0),
                )
            };
            let open_before = self.card_open == Some(which);
            if over(self.chip_rects[which])
                || self.card_pinned == Some(which)
                || (open_before && (over(card) || over(bridge)))
            {
                shown = Some(which);
            }
        }
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(p) = self.card_pinned {
                if !over(self.chip_rects[p]) && !over(self.card_rects[p]) {
                    self.card_pinned = None;
                    if shown == Some(p) && !over(self.chip_rects[p]) {
                        shown = None;
                    }
                }
            }
        }
        if shown.is_some() {
            actions.push(Action::Cards(shown == Some(0)));
        }
        self.card_open = shown;
        for which in 0..2 {
            let t = super::widgets::ease(super::widgets::anim(
                &ctx,
                Id::unique("card-open").with(which),
                shown == Some(which),
                if shown == Some(which) { 0.22 } else { 0.16 },
            ));
            let card = view.cards.as_ref().and_then(|c| {
                if which == 0 {
                    c.song.as_ref()
                } else {
                    c.player.as_ref()
                }
            });
            let chip = self.chip_rects[which];
            if t <= 0.0 || chip == Rect::NOTHING {
                self.card_rects[which] = Rect::NOTHING;
                continue;
            }
            let Some(card) = card.cloned() else { continue };
            self.card(ui, screen, which, chip, &card, t, actions);
        }
        self.chip_rects = [Rect::NOTHING; 2];
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        which: usize,
        chip: Rect,
        card: &Card,
        t: f32,
        actions: &mut Vec<Action>,
    ) {
        let sheet = screen.width() <= 520.0;
        let w = if sheet {
            screen.width() - 2.0 * style::GUTTER
        } else {
            W.min(screen.width() - 2.0 * style::GUTTER)
        };
        let inner_w = w - 2.0 * PAD;
        let h = self.card_layout(ui, card, inner_w, None, actions);
        let left = if sheet {
            screen.left() + style::GUTTER
        } else {
            chip.left()
                .min(screen.right() - style::GUTTER - w)
                .max(screen.left() + style::GUTTER)
        };
        let bottom = if sheet {
            super::bar::popup_bottom(screen)
        } else {
            super::bar::popup_host_bottom(chip)
        };
        let top = bottom - h - 2.0 * PAD + 10.0 * (1.0 - t);
        let rect = Rect::from_min_size(pos2(left, top), vec2(w, h + 2.0 * PAD));
        self.card_rects[which] = rect;
        self.places.panels.push(rect);
        egui::Area::new(Id::unique("card").with(which))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(t);
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, style::RADIUS, style::PANEL);
                super::widgets::probe(ui, || format!("card:{which}"), rect, None);
                self.card_layout(ui, card, inner_w, Some(rect.min + vec2(PAD, PAD)), actions);
            });
    }

    fn card_layout(
        &mut self,
        ui: &egui::Ui,
        card: &Card,
        w: f32,
        at: Option<egui::Pos2>,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let draw = at.is_some();
        let o = at.unwrap_or(pos2(0.0, 0.0));
        let p = ui.painter();
        let pic = 72.0;
        let tx = o.x + pic + 12.0;
        let tw = w - pic - 12.0;
        let title_font = font(16.0, Weight::Bold);
        let title_g = p.layout(card.title.clone(), title_font, style::TEXT, tw);
        let sub_font = font(12.0, Weight::Regular);
        let sub_text: String = card
            .sub
            .iter()
            .filter_map(|s| {
                if let Seg::Text(t) = s {
                    Some(t.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("");
        let flag = card.sub.iter().find_map(|s| {
            if let Seg::Flag(c) = s {
                Some(c.clone())
            } else {
                None
            }
        });
        let flag_w = if flag.is_some() { 16.0 + 4.0 } else { 0.0 };
        let sub_g = p.layout(sub_text, sub_font, style::DIM, (tw - flag_w).max(10.0));
        let bf = font(11.0, Weight::Semibold);
        let mut chips: Vec<(f32, f32, usize)> = Vec::new();
        let (mut bx, mut by) = (0.0f32, 0.0f32);
        let items = card.types.len() + card.badges.len();
        for i in 0..items {
            let bw = if i < card.types.len() {
                24.0
            } else {
                text_width(ui, &card.badges[i - card.types.len()].text, &bf) + 14.0
            };
            if bx > 0.0 && bx + bw > tw {
                bx = 0.0;
                by += 20.0 + 4.0;
            }
            chips.push((bx, by, i));
            bx += bw + 4.0;
        }
        let badges_h = if items > 0 { 6.0 + by + 20.0 } else { 0.0 };
        let text_h = title_g.size().y + 2.0 + sub_g.size().y + badges_h;
        let head_h = text_h.max(pic);
        if draw {
            let pr = Rect::from_min_size(pos2(o.x, o.y + (head_h - pic) / 2.0), vec2(pic, pic));
            let tex = if card.round {
                self.avatar.as_ref().and_then(|a| a.1.as_ref())
            } else {
                self.cover.as_ref().and_then(|c| c.1.as_ref())
            };
            let radius = if card.round { pic / 2.0 } else { 12.0 };
            p.rect_filled(pr, radius, rgba(255, 255, 255, 0.06));
            if let Some(tex) = tex {
                p.add(
                    egui::epaint::RectShape::filled(pr, radius, Color32::WHITE)
                        .with_texture(tex.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
                );
            }
            let mut y = o.y + (head_h - text_h) / 2.0;
            let title_rect = Rect::from_min_size(pos2(tx, y), title_g.size());
            let link_hover = card.title_url.is_some() && ui.rect_contains_pointer(title_rect);
            p.galley(title_rect.min, title_g.clone(), style::TEXT);
            if let Some(url) = &card.title_url {
                let r = ui
                    .interact(
                        title_rect,
                        Id::unique("card-title").with(card.round),
                        Sense::CLICK,
                    )
                    .on_hover_text(url.as_str());
                if link_hover {
                    for row in &title_g.rows {
                        let rr = row.rect().translate(title_rect.min.to_vec2());
                        p.hline(
                            rr.x_range(),
                            rr.bottom() - 2.0,
                            Stroke::new(1.0, style::TEXT),
                        );
                    }
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if r.clicked() {
                    actions.push(Action::OpenUrl(url.clone()));
                }
            }
            y += title_g.size().y + 2.0;
            let mut sx = tx;
            if let Some(cc) = &flag {
                if let Some(f) = self.flag(cc) {
                    let fr = Rect::from_min_size(pos2(sx, y + 3.0), vec2(16.0, 11.0));
                    p.image(
                        f,
                        fr,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                sx += flag_w;
            }
            p.galley(pos2(sx, y), sub_g.clone(), style::DIM);
            y += sub_g.size().y + 6.0;
            for (cx, cy, i) in &chips {
                let at = pos2(tx + cx, y + cy);
                if *i < card.types.len() {
                    let m = &card.types[*i];
                    let r = Rect::from_min_size(at, vec2(24.0, 20.0));
                    p.rect_filled(r, 6.0, m.bg);
                    p.rect_stroke(r, 6.0, Stroke::new(2.0, m.fg), StrokeKind::Inside);
                    match svg_texture(ui.ctx(), m.icon, false) {
                        Some(t) => {
                            p.image(
                                t.id(),
                                Rect::from_center_size(r.center(), vec2(13.0, 13.0)),
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        None => {
                            p.text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                m.name
                                    .chars()
                                    .next()
                                    .map(|c| c.to_ascii_uppercase().to_string())
                                    .unwrap_or_default(),
                                font(10.0, Weight::Bold),
                                Color32::WHITE,
                            );
                        }
                    }
                    super::widgets::probe(ui, || format!("card:type:{}", m.icon), r, None);
                    let _ = ui
                        .interact(r, Id::unique("card-type").with(*i), Sense::hover())
                        .on_hover_text(m.tip.as_str());
                } else {
                    let b = &card.badges[*i - card.types.len()];
                    let bw = text_width(ui, &b.text, &bf) + 14.0;
                    let r = Rect::from_min_size(at, vec2(bw, 18.0));
                    let (bg, fg) = match b.kind {
                        BadgeKind::Plain => (rgba(255, 255, 255, 0.1), style::TEXT),
                        BadgeKind::Color(c) => (c, Color32::WHITE),
                        BadgeKind::Ranked => {
                            (rgba(255, 196, 0, 0.25), Color32::from_rgb(0xff, 0xe0, 0x8a))
                        }
                        BadgeKind::Warn => {
                            (rgba(255, 80, 80, 0.3), Color32::from_rgb(0xff, 0xd0, 0xd0))
                        }
                    };
                    p.rect_filled(r, 9.0, bg);
                    p.text(r.center(), Align2::CENTER_CENTER, &b.text, bf.clone(), fg);
                    if !b.tip.is_empty() {
                        let _ = ui
                            .interact(
                                r,
                                Id::unique("card-badge").with(card.round).with(*i),
                                Sense::hover(),
                            )
                            .on_hover_text(b.tip.as_str());
                    }
                }
            }
        }
        let mut y = o.y + head_h;
        if !card.map_stats.is_empty() {
            y += 12.0;
            let lf = font(12.5, Weight::Regular);
            let vf = font(12.5, Weight::Semibold);
            for line in &card.map_stats {
                let mut x = o.x + 20.0;
                if draw {
                    let ir = Rect::from_min_size(pos2(o.x, y + 2.0), vec2(14.0, 14.0));
                    match line.icon {
                        Some(StatIcon::Svg(name)) => {
                            if let Some(t) = svg_texture(ui.ctx(), name, true) {
                                p.image(
                                    t.id(),
                                    ir,
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    style::FAINT,
                                );
                                super::widgets::probe(
                                    ui,
                                    || format!("card:stat:svg:{name}"),
                                    ir,
                                    None,
                                );
                            }
                        }
                        Some(StatIcon::Icon(icon)) => self.icons.paint(ui, icon, ir, style::FAINT),
                        None => {}
                    }
                    for (k, part) in line.parts.iter().enumerate() {
                        if k > 0 {
                            let r = p.text(
                                pos2(x, y + 9.0),
                                Align2::LEFT_CENTER,
                                "|",
                                lf.clone(),
                                style::FAINT,
                            );
                            x = r.right() + 6.0;
                        }
                        let start = x;
                        let after_label = format!(" {}", part.label);
                        let segs: [(&str, bool); 2] = if part.after {
                            [(part.value.as_str(), true), (after_label.as_str(), false)]
                        } else {
                            [(part.label.as_str(), false), (part.value.as_str(), true)]
                        };
                        for (s, bold) in segs {
                            let r = p.text(
                                pos2(x, y + 9.0),
                                Align2::LEFT_CENTER,
                                s,
                                if bold { vf.clone() } else { lf.clone() },
                                if bold { style::TEXT } else { style::DIM },
                            );
                            x = r.right();
                        }
                        if !part.tip.is_empty() {
                            let _ = ui
                                .interact(
                                    Rect::from_min_max(pos2(start, y), pos2(x, y + 18.0)),
                                    Id::unique("card-stat").with(y as i32).with(k),
                                    Sense::hover(),
                                )
                                .on_hover_text(part.tip.as_str());
                        }
                        x += 6.0;
                    }
                }
                y += 18.0 + 3.0;
            }
            y -= 3.0;
        }
        if !card.stats.is_empty() {
            y += 12.0;
            let cw = (w - 12.0) / 3.0;
            let rows = card.stats.len().div_ceil(3);
            if draw {
                for (i, s) in card.stats.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(
                            o.x + (i % 3) as f32 * (cw + 6.0),
                            y + (i / 3) as f32 * (44.0 + 6.0),
                        ),
                        vec2(cw, 44.0),
                    );
                    p.rect_filled(r, 10.0, rgba(255, 255, 255, 0.05));
                    let color = match s.class {
                        StatClass::Plain => style::TEXT,
                        StatClass::Pp => Color32::from_rgb(0xa8, 0xb1, 0xff),
                        StatClass::Good => Color32::from_rgb(0x8f, 0xf0, 0xa4),
                        StatClass::Bad => Color32::from_rgb(0xff, 0x9c, 0x9c),
                    };
                    let vf = font(14.0, Weight::Bold);
                    p.text(
                        pos2(r.left() + 8.0, r.top() + 7.0),
                        Align2::LEFT_TOP,
                        super::widgets::ellipsize(ui, &s.value, &vf, cw - 16.0),
                        vf,
                        color,
                    );
                    let spaced: String = s
                        .label
                        .to_uppercase()
                        .chars()
                        .flat_map(|c| [c, '\u{200a}'])
                        .collect();
                    p.text(
                        pos2(r.left() + 8.0, r.top() + 7.0 + 19.0),
                        Align2::LEFT_TOP,
                        spaced.trim_end(),
                        font(10.0, Weight::Regular),
                        style::FAINT,
                    );
                }
            }
            y += rows as f32 * (44.0 + 6.0) - 6.0;
        }
        if !card.lines.is_empty() {
            y += 10.0;
            for line in &card.lines {
                if draw {
                    let mut x = o.x;
                    for (s, bold) in line {
                        let r = p.text(
                            pos2(x, y),
                            Align2::LEFT_TOP,
                            s,
                            if *bold {
                                font(12.0, Weight::Semibold)
                            } else {
                                font(12.0, Weight::Regular)
                            },
                            if *bold { style::TEXT } else { style::DIM },
                        );
                        x = r.right();
                    }
                }
                y += 16.0 + 3.0;
            }
            y -= 3.0;
        }
        if !card.links.is_empty() {
            y += 12.0;
            let lf = font(12.0, Weight::Regular);
            let mut x = o.x;
            for (i, l) in card.links.iter().enumerate() {
                let icon_w = l.icon.width();
                let lw = 10.0 + icon_w + 5.0 + text_width(ui, &l.label, &lf) + 10.0;
                if draw {
                    let r = Rect::from_min_size(pos2(x, y), vec2(lw, 26.0));
                    let resp = ui
                        .interact(
                            r,
                            Id::unique("card-link").with(card.round).with(i),
                            Sense::CLICK,
                        )
                        .on_hover_text(l.url.as_str());
                    p.rect_filled(
                        r,
                        13.0,
                        if resp.hovered() {
                            rgba(255, 255, 255, 0.16)
                        } else {
                            rgba(255, 255, 255, 0.08)
                        },
                    );
                    let icon_r = Rect::from_min_size(
                        pos2(r.left() + 10.0, r.center().y - icon_w / 2.0),
                        vec2(icon_w, icon_w),
                    );
                    let logo = match l.icon {
                        LinkIcon::Icon(icon) => {
                            self.icons.paint(ui, icon, icon_r, style::TEXT);
                            None
                        }
                        LinkIcon::BeatLeader => svg_texture(ui.ctx(), "beatleader", false),
                        LinkIcon::BeatSaver => beatsaver_texture(ui.ctx()),
                    };
                    if let Some(t) = logo {
                        p.image(
                            t.id(),
                            icon_r,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    p.text(
                        pos2(r.left() + 10.0 + icon_w + 5.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &l.label,
                        lf.clone(),
                        style::TEXT,
                    );
                    super::widgets::probe(
                        ui,
                        || format!("cardlink:{}:{}", card.round as u8, l.label),
                        r,
                        None,
                    );
                    if resp.clicked() {
                        actions.push(Action::OpenUrl(l.url.clone()));
                    }
                }
                x += lw + 6.0;
            }
            y += 26.0;
        }
        y - o.y
    }
}
