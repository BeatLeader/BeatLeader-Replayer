use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::icons::Icon;
use super::style::{self, font, rgba, Weight};
use super::widgets::{ellipsize, glass, text_width};
use super::{Action, RandomAction, Ui};
use crate::app::custom_models::ModelKind;

const HELP: [(&str, Icon, &[(&[&str], &str)]); 6] = [
    ("Playback Controls", Icon::Play, &[
        (&["Space", "K"], "Play / Pause"),
        (&["←", "J"], "Skip backward (hold Shift for the short step; both steps in Playback settings)"),
        (&["→", "L"], "Skip forward (hold Shift for the short step)"),
        (&[","], "Previous beat (hold Shift for 0.1 beat)"),
        (&["."], "Next beat (hold Shift for 0.1 beat)"),
        (&["I"], "Skip intro / outro"),
        (&["Scroll"], "Scroll over the scene or the timeline to seek (hold Shift for fine adjust; the scene: \"Mouse wheel seeks\" in Playback settings)"),
    ]),
    ("Map view", Icon::Bookmark, &[
        (&["Scroll"], "Over the scene: step the song by the first seek box (beats, on its grid)"),
        (&["Ctrl", "Scroll"], "Over the scene: step by the second seek box"),
        (&["["], "Previous bookmark"),
        (&["]"], "Next bookmark"),
    ]),
    ("Speed & Settings", Icon::GaugeSimple, &[
        (&["+", "="], "Increase playback speed"),
        (&["-"], "Decrease playback speed"),
        (&["U"], "Toggle auto speed controls"),
        (&["O"], "Toggle loop replays"),
    ]),
    ("Audio Controls", Icon::VolumeUp, &[
        (&["↑"], "Increase volume (hold Shift for fine adjust)"),
        (&["↓"], "Decrease volume (hold Shift for fine adjust)"),
        (&["M"], "Mute / Unmute"),
    ]),
    ("Display Controls", Icon::Graphics, &[
        (&["F"], "Toggle fullscreen"),
        (&["H"], "Show / Hide controls"),
        (&["F2"], "Show this help guide"),
        (&["Ctrl", "O"], "Open a replay or a map"),
        (&["Ctrl", "+"], "Larger UI (Ctrl - smaller, Ctrl 0 back to 100%)"),
    ]),
    ("Camera Controls", Icon::Video, &[
        (&["Shift", "F"], "Toggle POV / Free camera"),
        (&["Shift", "Q"], "Move camera to left view"),
        (&["Shift", "R"], "Move camera to center view"),
        (&["Shift", "E"], "Move camera to right view"),
        (&["W", "A", "S", "D"], "Move the free camera (X / C: down / up), drag to look"),
    ]),
];

#[derive(Clone, Debug)]
pub struct Notice {
    pub text: String,
    pub icon: Option<Icon>,
    pub age: f32,
}

pub const NOTICE_SECONDS: f32 = 1.5;
const FADE: f32 = 0.2;

impl Ui {
    pub(super) fn notice(&mut self, ui: &egui::Ui, screen: Rect, n: &Notice) {
        let t = if n.age < FADE {
            n.age / FADE
        } else if n.age > NOTICE_SECONDS {
            1.0 - ((n.age - NOTICE_SECONDS) / FADE).min(1.0)
        } else {
            1.0
        };
        if t <= 0.0 {
            return;
        }
        let k = super::widgets::ease(t);
        let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::unique("notice"),
        ));
        let tf = font(17.0, Weight::Semibold);
        let nf = font(11.0, Weight::Regular);
        let w = (text_width(ui, &n.text, &tf) + 56.0)
            .max(200.0)
            .max(text_width(ui, "F2 for info", &nf) + 70.0);
        let h = 18.0 + 34.0 + 10.0 + 22.0 + 10.0 + 16.0 + 18.0;
        let bottom = screen.bottom() - style::BAR_H - 60.0 + (1.0 - k) * 20.0;
        let r = Rect::from_min_size(pos2(screen.center().x - w / 2.0, bottom - h), vec2(w, h));
        p.rect_filled(r, 18.0, style::GLASS.gamma_multiply(k));
        p.rect_stroke(
            r,
            18.0,
            Stroke::new(1.0, style::BORDER.gamma_multiply(k)),
            StrokeKind::Inside,
        );
        let icon =
            Rect::from_center_size(pos2(r.center().x, r.top() + 18.0 + 17.0), vec2(34.0, 34.0));
        if let Some(tex) = n.icon.and_then(|icon| {
            let px = (34.0 * ui.ctx().pixels_per_point()).round() as u32;
            self.icons.texture(&self.ctx, icon, px)
        }) {
            p.image(
                tex,
                icon,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                style::ACCENT.gamma_multiply(k),
            );
        }
        p.text(
            pos2(r.center().x, icon.bottom() + 10.0 + 11.0),
            Align2::CENTER_CENTER,
            &n.text,
            tf,
            Color32::from_rgb(0xfa, 0xfa, 0xfa).gamma_multiply(k),
        );
        let ny = icon.bottom() + 10.0 + 22.0 + 10.0 + 8.0;
        let kf = font(10.0, Weight::Semibold);
        let kw = text_width(ui, "F2", &kf) + 10.0;
        let rest = " for info";
        let total = kw + text_width(ui, rest, &nf);
        let kx = r.center().x - total / 2.0;
        let kr = Rect::from_min_size(pos2(kx, ny - 8.0), vec2(kw, 16.0));
        p.rect_filled(kr, 3.0, rgba(255, 255, 255, 0.08).gamma_multiply(k));
        p.rect_stroke(
            kr,
            3.0,
            Stroke::new(1.0, rgba(255, 255, 255, 0.15).gamma_multiply(k)),
            StrokeKind::Inside,
        );
        p.text(
            kr.center(),
            Align2::CENTER_CENTER,
            "F2",
            kf,
            rgba(255, 255, 255, 0.6).gamma_multiply(k),
        );
        p.text(
            pos2(kr.right(), ny),
            Align2::LEFT_CENTER,
            rest,
            nf,
            rgba(255, 255, 255, 0.4).gamma_multiply(k),
        );
    }

    pub(super) fn random_panel(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        r: &crate::app::random_replay::RandomView,
        actions: &mut Vec<Action>,
    ) {
        let w = 320f32.min(screen.width() - 2.0 * style::GUTTER);
        let h = 12.0 + 60.0 + 4.0 + 26.0 + 12.0;
        let rect = Rect::from_min_size(
            pos2(
                screen.right() - style::GUTTER - w,
                screen.bottom() - style::BAR_H - 16.0 - h,
            ),
            vec2(w, h),
        );
        egui::Area::new(Id::unique("random-replay"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, style::RADIUS, style::PANEL);
                let img = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(60.0, 60.0));
                let tex = r
                    .cover
                    .as_ref()
                    .and_then(|b| self.start_cover("random-replay-cover", b));
                match tex {
                    Some(t) => {
                        ui.painter().add(
                            egui::epaint::RectShape::filled(img, 10.0, Color32::WHITE)
                                .with_texture(
                                    t,
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                ),
                        );
                    }
                    None => {
                        ui.painter()
                            .rect_filled(img, 10.0, rgba(255, 255, 255, 0.06));
                    }
                }
                for (i, (icon, what, tip)) in [
                    (
                        Icon::Xmark,
                        RandomAction::Cancel,
                        "Cancel random replay playing",
                    ),
                    (
                        Icon::RotateRight,
                        RandomAction::Reroll,
                        "Reroll random selection",
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let b = Rect::from_min_size(
                        pos2(img.left() + i as f32 * 30.0, img.bottom() + 4.0),
                        vec2(28.0, 26.0),
                    );
                    let resp = ui
                        .interact(b, Id::unique("random-button").with(i), Sense::CLICK)
                        .on_hover_text(tip);
                    if resp.hovered() {
                        ui.painter().rect_filled(b, 7.0, style::HOVER);
                    }
                    self.icons.paint(
                        ui,
                        icon,
                        Rect::from_center_size(b.center(), vec2(14.0, 14.0)),
                        style::TEXT,
                    );
                    if resp.clicked() {
                        actions.push(Action::Random(what));
                    }
                }
                let tx = img.right() + 12.0;
                let tw = rect.right() - 12.0 - tx;
                let nf = font(13.0, Weight::Bold);
                let next = r.countdown.clone();
                let nr = Rect::from_min_size(
                    pos2(tx, img.top()),
                    vec2(text_width(ui, &next, &nf).min(tw), 20.0),
                );
                let resp = ui
                    .interact(nr, Id::unique("random-next"), Sense::CLICK)
                    .on_hover_text("Play it now");
                ui.painter().text(
                    pos2(tx, nr.center().y),
                    Align2::LEFT_CENTER,
                    &next,
                    nf,
                    if resp.hovered() {
                        style::ACCENT_HOVER
                    } else {
                        style::TEXT
                    },
                );
                if resp.clicked() {
                    actions.push(Action::Random(RandomAction::Play));
                }
                let f = font(13.0, Weight::Regular);
                ui.painter().text(
                    pos2(tx, img.top() + 20.0 + 4.0 + 9.0),
                    Align2::LEFT_CENTER,
                    ellipsize(ui, &r.player, &f, tw),
                    f.clone(),
                    style::TEXT,
                );
                ui.painter().text(
                    pos2(tx, img.top() + 20.0 + 4.0 + 18.0 + 4.0 + 9.0),
                    Align2::LEFT_CENTER,
                    ellipsize(ui, &r.song, &f, tw),
                    f,
                    style::DIM,
                );
            });
    }

    pub(super) fn context_menu_panel(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        at: egui::Pos2,
        actions: &mut Vec<Action>,
    ) {
        let items = [
            ("Copy URL", false, false),
            ("Copy URL with time and speed", true, false),
            ("Copy URL with time, speed and camera", true, true),
            ("Copy app link", true, true),
        ];
        let f = font(13.0, Weight::Regular);
        let w = items
            .iter()
            .map(|i| text_width(ui, i.0, &f))
            .fold(0.0, f32::max)
            + 10.0
            + 18.0
            + 10.0
            + 10.0
            + 8.0;
        let add = self.add_base.clone();
        let h = (items.len() + usize::from(add.is_some())) as f32 * 32.0 + 8.0;
        let pos = pos2(
            (at.x - 10.0).clamp(screen.left() + 4.0, screen.right() - w - 4.0),
            (at.y - 10.0).clamp(screen.top() + 4.0, screen.bottom() - h - 4.0),
        );
        let mut close = false;
        self.places
            .context_menu
            .push(Rect::from_min_size(pos, vec2(w, h)));
        egui::Area::new(Id::unique("ctx-menu"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                glass(ui, rect, 12.0, style::PANEL);
                for (i, (label, time, camera)) in items.into_iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(rect.left() + 4.0, rect.top() + 4.0 + i as f32 * 32.0),
                        vec2(w - 8.0, 32.0),
                    );
                    let resp = ui.interact(r, Id::unique("ctx-item").with(i), Sense::CLICK);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, rgba(255, 255, 255, 0.1));
                    }
                    self.icons.paint(
                        ui,
                        Icon::Link,
                        Rect::from_center_size(
                            pos2(r.left() + 10.0 + 9.0, r.center().y),
                            vec2(14.0, 14.0),
                        ),
                        style::DIM,
                    );
                    ui.painter().text(
                        pos2(r.left() + 10.0 + 18.0 + 10.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        f.clone(),
                        style::TEXT,
                    );
                    let app_link = i == 3;
                    super::widgets::probe(
                        ui,
                        || {
                            format!(
                                "ctx:{}",
                                if app_link {
                                    "copyAppLink".to_owned()
                                } else {
                                    format!("copy{i}")
                                }
                            )
                        },
                        r,
                        None,
                    );
                    if resp.clicked() {
                        actions.push(if app_link {
                            Action::CopyAppLink
                        } else {
                            Action::CopyLink { time, camera }
                        });
                        close = true;
                    }
                }
                if let Some(t) = &add {
                    let r = Rect::from_min_size(
                        pos2(
                            rect.left() + 4.0,
                            rect.top() + 4.0 + items.len() as f32 * 32.0,
                        ),
                        vec2(w - 8.0, 32.0),
                    );
                    let resp = ui.interact(r, Id::unique("ctx-item-add"), Sense::CLICK);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, rgba(255, 255, 255, 0.1));
                    }
                    self.icons.paint(
                        ui,
                        Icon::Plus,
                        Rect::from_center_size(
                            pos2(r.left() + 10.0 + 9.0, r.center().y),
                            vec2(14.0, 14.0),
                        ),
                        style::DIM,
                    );
                    ui.painter().text(
                        pos2(r.left() + 10.0 + 18.0 + 10.0, r.center().y),
                        Align2::LEFT_CENTER,
                        "Add to playlist…",
                        f.clone(),
                        style::TEXT,
                    );
                    super::widgets::probe(ui, || "ctx:addToPlaylist".into(), r, None);
                    if resp.clicked() {
                        self.playlist_picker = Some((Some(t.clone()), None));
                        close = true;
                    }
                }
            });
        if close {
            self.context_menu = None;
        }
    }

    pub(super) fn help(&mut self, ui: &egui::Ui, screen: Rect) {
        let ctx = ui.ctx().clone();
        let mut close = false;
        egui::Area::new(Id::unique("help-back"))
            .fixed_pos(screen.min)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                let (rect, r) = ui.allocate_exact_size(screen.size(), Sense::CLICK);
                ui.painter().rect_filled(rect, 0.0, rgba(0, 0, 0, 0.6));
                if r.clicked() {
                    close = true;
                }
            });
        let w = (screen.width() * 0.8).min(1100.0);
        let h = (screen.height() * 0.8).min(860.0);
        let rect = Rect::from_center_size(screen.center(), vec2(w, h));
        egui::Area::new(Id::unique("help"))
            .fixed_pos(rect.min)
            .order(egui::Order::Tooltip)
            .show(&ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, 22.0, style::PANEL);
                let head = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 76.0));
                ui.painter().hline(
                    head.x_range(),
                    head.bottom(),
                    Stroke::new(1.0, style::BORDER),
                );
                self.icons.paint(
                    ui,
                    Icon::Keyboard,
                    Rect::from_min_size(
                        pos2(head.left() + 32.0, head.center().y - 13.0),
                        vec2(26.0, 26.0),
                    ),
                    style::ACCENT,
                );
                ui.painter().text(
                    pos2(head.left() + 32.0 + 26.0 + 14.0, head.center().y),
                    Align2::LEFT_CENTER,
                    "Keyboard Shortcuts",
                    font(26.0, Weight::Bold),
                    Color32::from_rgb(0xfa, 0xfa, 0xfa),
                );
                let cb = Rect::from_center_size(
                    pos2(head.right() - 32.0 - 17.0, head.center().y),
                    vec2(34.0, 34.0),
                );
                let cr = ui
                    .interact(cb, Id::unique("help-close"), Sense::CLICK)
                    .on_hover_text("Close (F2 or ESC)");
                if cr.hovered() {
                    ui.painter().rect_filled(cb, 8.0, rgba(232, 49, 125, 0.2));
                }
                self.icons.paint(
                    ui,
                    Icon::Xmark,
                    Rect::from_center_size(cb.center(), vec2(18.0, 18.0)),
                    if cr.hovered() {
                        style::ACCENT
                    } else {
                        Color32::from_rgb(0xfa, 0xfa, 0xfa)
                    },
                );
                if cr.clicked() {
                    close = true;
                }
                let body = Rect::from_min_max(
                    pos2(rect.left() + 32.0, head.bottom() + 28.0),
                    pos2(rect.right() - 32.0, rect.bottom() - 56.0),
                );
                let cols = ((body.width() + 26.0) / (380.0 + 26.0)).floor().max(1.0) as usize;
                let cw = (body.width() - 26.0 * (cols as f32 - 1.0)) / cols as f32;
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
                egui::ScrollArea::vertical()
                    .id_salt("help-body")
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        let top = ui.cursor().top();
                        let x0 = ui.cursor().left();
                        let mut col_y = vec![top; cols];
                        let kf = font(11.0, Weight::Semibold);
                        let df = font(13.0, Weight::Regular);
                        for (si, (title, icon, keys)) in HELP.iter().enumerate() {
                            let c = (0..cols)
                                .min_by(|a, b| col_y[*a].total_cmp(&col_y[*b]))
                                .unwrap_or(si % cols);
                            let x = x0 + c as f32 * (cw + 26.0);
                            let mut y = col_y[c];
                            self.icons.paint(
                                ui,
                                *icon,
                                Rect::from_min_size(pos2(x, y + 2.0), vec2(17.0, 17.0)),
                                style::ACCENT,
                            );
                            ui.painter().text(
                                pos2(x + 27.0, y + 10.0),
                                Align2::LEFT_CENTER,
                                *title,
                                font(17.0, Weight::Semibold),
                                style::ACCENT,
                            );
                            y += 32.0;
                            for (ks, what) in keys.iter() {
                                let mut kx = x;
                                for (i, k) in ks.iter().enumerate() {
                                    if i > 0 {
                                        kx += 4.0;
                                    }
                                    let kw = text_width(ui, k, &kf).max(10.0) + 14.0;
                                    let kr = Rect::from_min_size(pos2(kx, y), vec2(kw, 24.0));
                                    ui.painter().rect_filled(kr, 6.0, rgba(255, 255, 255, 0.08));
                                    ui.painter().rect_stroke(
                                        kr,
                                        6.0,
                                        Stroke::new(1.0, rgba(255, 255, 255, 0.15)),
                                        StrokeKind::Inside,
                                    );
                                    ui.painter().text(
                                        kr.center(),
                                        Align2::CENTER_CENTER,
                                        *k,
                                        kf.clone(),
                                        style::TEXT,
                                    );
                                    kx = kr.right();
                                }
                                let dx = x + 150f32.max(kx - x + 12.0);
                                let g = ui.painter().layout(
                                    what.to_string(),
                                    df.clone(),
                                    style::DIM,
                                    (x + cw - dx).max(80.0),
                                );
                                let gh = g.size().y;
                                ui.painter().galley(pos2(dx, y + 12.0 - 8.5), g, style::DIM);
                                y += 24.0f32.max(gh + 7.0) + 6.0;
                            }
                            col_y[c] = y + 26.0;
                        }
                        let used = col_y.iter().fold(top, |a, b| a.max(*b)) - top;
                        ui.allocate_space(vec2(body.width(), used));
                    });
                let fy = rect.bottom() - 28.0;
                ui.painter().text(
                    pos2(rect.center().x, fy),
                    Align2::CENTER_CENTER,
                    "Press F2 or ESC to close",
                    font(13.0, Weight::Regular),
                    style::FAINT,
                );
            });
        if close {
            self.help_open = false;
        }
    }

    pub(super) fn drop_overlay(&self, ui: &egui::Ui, screen: Rect) {
        let p = ui
            .painter()
            .clone()
            .with_layer_id(egui::LayerId::new(egui::Order::Tooltip, Id::unique("drop")));
        p.rect_filled(screen, 0.0, rgba(0, 0, 0, 0.55));
        let r = screen.shrink(1.5);
        let dash = |a: egui::Pos2, b: egui::Pos2| {
            let len = (b - a).length();
            let dir = (b - a) / len.max(1.0);
            let mut s = 0.0;
            while s < len {
                p.line_segment(
                    [a + dir * s, a + dir * (s + 9.0).min(len)],
                    Stroke::new(3.0, Color32::from_gray(0x88)),
                );
                s += 15.0;
            }
        };
        dash(r.left_top(), r.right_top());
        dash(r.right_top(), r.right_bottom());
        dash(r.right_bottom(), r.left_bottom());
        dash(r.left_bottom(), r.left_top());
        p.text(
            screen.center(),
            Align2::CENTER_CENTER,
            "Drop a .bsor (and its map .zip), a map .zip alone, or a map's folder",
            font(18.0, Weight::Regular),
            style::TEXT,
        );
    }

    pub(super) fn crash_box(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        message: &str,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let ctx = ui.ctx().clone();
        let mut buttons = vec![(
            "Reload",
            "The app again, at the replay's time",
            "crashReload",
            Action::Reload,
        )];
        if self.crash_vivify {
            buttons.push((
                "Play on without Vivify",
                "The app again at the replay's time, without the map's Vivify content",
                "crashNoVivify",
                Action::ReloadNoVivify,
            ));
        }
        if ModelKind::ALL.iter().any(|k| s.truthy(k.enabled_key())) {
            buttons.push((
                "Play on without custom models",
                "The app again at the replay's time, with the custom saber, notes and walls switched off in Settings",
                "crashNoCustomModels",
                Action::ReloadNoCustomModels,
            ));
        }
        egui::Area::new(Id::unique("crash"))
            .fixed_pos(screen.min)
            .order(egui::Order::Tooltip)
            .show(&ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::CLICK);
                ui.painter().rect_filled(rect, 0.0, rgba(0, 0, 0, 0.6));
                let w = 760f32.min(screen.width() - 32.0);
                let f = font(15.0, Weight::Regular);
                let title = ui.painter().layout(
                    "The player crashed:".to_owned(),
                    f.clone(),
                    style::TEXT,
                    w,
                );
                let msg = ui.painter().layout(
                    message.to_owned(),
                    font(12.0, Weight::Regular),
                    rgba(243, 243, 247, 0.85),
                    w,
                );
                let bf = font(13.0, Weight::Semibold);
                let widths: Vec<f32> = buttons
                    .iter()
                    .map(|b| text_width(ui, b.0, &bf) + 32.0)
                    .collect();
                let row = widths.iter().sum::<f32>() + 8.0 * (widths.len() - 1) as f32;
                let stacked = row > w;
                let buttons_h = if stacked {
                    40.0 * widths.len() as f32 - 8.0
                } else {
                    32.0
                };
                let h = title.size().y
                    + 12.0
                    + msg.size().y.min(screen.height() * 0.4)
                    + 12.0
                    + buttons_h;
                let mut y = screen.center().y - h / 2.0;
                let x = screen.center().x - w / 2.0;
                ui.painter().galley(
                    pos2(screen.center().x - title.size().x / 2.0, y),
                    title.clone(),
                    style::TEXT,
                );
                y += title.size().y + 12.0;
                let mh = msg.size().y.min(screen.height() * 0.4);
                ui.painter()
                    .with_clip_rect(Rect::from_min_size(pos2(x, y), vec2(w, mh)))
                    .galley(pos2(x, y), msg, style::TEXT);
                y += mh + 12.0;
                let mut x = screen.center().x - row / 2.0;
                for (i, ((label, tip, probe, action), bw)) in
                    buttons.into_iter().zip(widths).enumerate()
                {
                    let r = if stacked {
                        Rect::from_min_size(
                            pos2(screen.center().x - bw / 2.0, y + 40.0 * i as f32),
                            vec2(bw, 32.0),
                        )
                    } else {
                        let r = Rect::from_min_size(pos2(x, y), vec2(bw, 32.0));
                        x += bw + 8.0;
                        r
                    };
                    let resp = ui
                        .interact(r, Id::unique(probe), Sense::CLICK)
                        .on_hover_text(tip);
                    let (fill, text) = match (i, resp.hovered()) {
                        (0, true) => (style::ACCENT_HOVER, Color32::WHITE),
                        (0, false) => (style::ACCENT, Color32::WHITE),
                        (_, true) => (rgba(255, 255, 255, 0.16), style::TEXT),
                        (_, false) => (rgba(255, 255, 255, 0.09), style::TEXT),
                    };
                    ui.painter().rect_filled(r, 10.0, fill);
                    ui.painter()
                        .text(r.center(), Align2::CENTER_CENTER, label, bf.clone(), text);
                    super::widgets::probe(ui, || format!("button:{probe}"), r, None);
                    if resp.clicked() {
                        actions.push(action);
                    }
                }
            });
    }
}
