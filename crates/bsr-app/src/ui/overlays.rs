use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, glass, text_width};
use crate::ui::{Action, SkipKind, Ui, View};

const STATUS_BESIDE_PLAYLIST_MIN_WIDTH: f32 = 640.0;
const HOME_ICON_ONLY_MAX_WIDTH: f32 = 520.0;
const SKIP_BUTTON_H: f32 = 34.0;

struct SideViewButton {
    name: &'static str,
    side_view: Option<usize>,
    left: bool,
    top: bool,
}

const SIDE_VIEW_BUTTONS: [SideViewButton; 4] = [
    SideViewButton {
        name: "Back",
        side_view: Some(0),
        left: false,
        top: false,
    },
    SideViewButton {
        name: "Right",
        side_view: Some(1),
        left: false,
        top: true,
    },
    SideViewButton {
        name: "Top",
        side_view: Some(2),
        left: true,
        top: false,
    },
    SideViewButton {
        name: "Main",
        side_view: None,
        left: true,
        top: true,
    },
];

const EXIT_FULLSCREEN_BARS: [[f32; 4]; 8] = [
    [6.0, 3.0, 8.0, 8.0],
    [2.0, 6.0, 8.0, 8.0],
    [12.0, 3.0, 14.0, 8.0],
    [12.0, 6.0, 18.0, 8.0],
    [12.0, 12.0, 14.0, 17.0],
    [12.0, 12.0, 18.0, 14.0],
    [6.0, 12.0, 8.0, 17.0],
    [2.0, 12.0, 8.0, 14.0],
];
const ENTER_FULLSCREEN_BARS: [[f32; 4]; 8] = [
    [2.0, 3.0, 7.0, 5.0],
    [2.0, 3.0, 4.0, 8.0],
    [13.0, 3.0, 18.0, 5.0],
    [16.0, 3.0, 18.0, 8.0],
    [13.0, 15.0, 18.0, 17.0],
    [16.0, 12.0, 18.0, 17.0],
    [2.0, 15.0, 7.0, 17.0],
    [2.0, 12.0, 4.0, 17.0],
];

impl Ui {
    pub(super) fn status(&mut self, ui: &egui::Ui, screen: Rect, view: &View) {
        if view.status.is_empty() || view.error.is_some() {
            return;
        }
        let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
            egui::Order::Background,
            Id::unique("status"),
        ));
        let f = font(13.0, Weight::Regular);
        let (right, top) = match (
            view.playlist.is_some(),
            screen.width() > STATUS_BESIDE_PLAYLIST_MIN_WIDTH,
        ) {
            (true, true) => (372.0, 12.0),
            (true, false) => (style::GUTTER, 72.0),
            _ => (style::GUTTER, 12.0),
        };
        let mut pos = pos2(screen.right() - right, screen.top() + top);
        for line in view.status.split('\n') {
            p.text(
                pos + vec2(1.0, 1.0),
                Align2::RIGHT_TOP,
                line,
                f.clone(),
                rgba(0, 0, 0, 0.8),
            );
            let r = p.text(
                pos,
                Align2::RIGHT_TOP,
                line,
                f.clone(),
                Color32::from_gray(0xaa),
            );
            widgets::probe(ui, || format!("status:{line}"), r, None);
            pos.y += r.height().max(16.0);
        }
    }

    pub(super) fn error_box(&mut self, ui: &egui::Ui, screen: Rect, message: &str) {
        let p = ui
            .painter()
            .clone()
            .with_layer_id(egui::LayerId::new(egui::Order::Middle, Id::unique("error")));
        p.rect_filled(screen, 0.0, rgba(0, 0, 0, 0.6));
        let galley = p.layout(
            message.to_owned(),
            font(15.0, Weight::Regular),
            style::TEXT,
            (screen.width() - 32.0).min(640.0),
        );
        let pos = screen.center() - galley.size() / 2.0;
        p.galley(pos, galley, style::TEXT);
    }

    pub(super) fn diag_line(&self, ui: &egui::Ui, screen: Rect, line: &str) {
        let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
            egui::Order::Background,
            Id::unique("diag"),
        ));
        let at = pos2(screen.right() - 8.0, screen.bottom() - style::BAR_H - 8.0);
        let f = font(11.0, Weight::Regular);
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            p.text(
                at + vec2(dx, dy),
                Align2::RIGHT_BOTTOM,
                line,
                f.clone(),
                rgba(0, 0, 0, 0.6),
            );
        }
        let r = p.text(
            at,
            Align2::RIGHT_BOTTOM,
            line,
            f,
            Color32::from_rgb(0xaa, 0xaa, 0xaa),
        );
        widgets::probe(ui, || format!("diag:{line}"), r, None);
    }

    pub(super) fn skip_button(
        &self,
        ui: &egui::Ui,
        screen: Rect,
        skip: SkipKind,
        actions: &mut Vec<Action>,
    ) {
        let label = match skip {
            SkipKind::Intro => "Skip intro (i)",
            SkipKind::Outro => "Skip outro (i)",
        };
        let f = font(13.0, Weight::Semibold);
        let w = text_width(ui, label, &f) + 32.0;
        let pos = pos2(
            screen.left() + style::GUTTER,
            screen.bottom() - style::BAR_H - 16.0 - SKIP_BUTTON_H,
        );
        egui::Area::new(Id::unique("skip-intro"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, r) = ui.allocate_exact_size(vec2(w, SKIP_BUTTON_H), Sense::CLICK);
                let rect = if r.is_pointer_button_down_on() {
                    rect.shrink(rect.width() * 0.02)
                } else {
                    rect
                };
                glass(
                    ui,
                    rect,
                    17.0,
                    if r.hovered() {
                        style::PANEL
                    } else {
                        style::GLASS
                    },
                );
                ui.painter()
                    .text(rect.center(), Align2::CENTER_CENTER, label, f, style::TEXT);
                widgets::probe(ui, || "button:skip".to_owned(), rect, None);
                if r.clicked() {
                    actions.push(Action::Skip);
                }
            });
    }

    pub(super) fn side_view_buttons(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        fade: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let size = screen.width() * 0.015;
        for button in &SIDE_VIEW_BUTTONS {
            let name = button.name;
            let available = match button.side_view {
                None => view.side_fullscreen.is_some(),
                Some(_) => s.truthy(&format!("orthographic{name}Enabled")),
            };
            if !available {
                continue;
            }
            let x = if button.left {
                screen.left() + screen.width() * 0.005
            } else {
                screen.right() - screen.width() * 0.005 - size
            };
            let y = if button.top {
                screen.top() + screen.height() * 0.25
            } else {
                screen.bottom() - screen.height() * 0.25 - size
            };
            let rect = Rect::from_min_size(pos2(x, y), vec2(size, size));
            let filling = view.side_fullscreen == button.side_view && button.side_view.is_some();
            egui::Area::new(Id::unique("side-fullscreen").with(name))
                .fixed_pos(rect.min)
                .order(egui::Order::Middle)
                .show(ui.ctx(), |ui| {
                    ui.multiply_opacity(fade);
                    let (r, resp) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                    let unit = r.width() / 20.0;
                    let at = |x: f32, y: f32| pos2(r.left() + x * unit, r.top() + y * unit);
                    let bars = if filling {
                        EXIT_FULLSCREEN_BARS
                    } else {
                        ENTER_FULLSCREEN_BARS
                    };
                    for b in bars {
                        ui.painter().rect_filled(
                            Rect::from_min_max(at(b[0], b[1]), at(b[2], b[3])),
                            0.0,
                            Color32::WHITE,
                        );
                    }
                    widgets::probe(ui, || format!("sideFullscreen:{name}"), r, Some(filling));
                    if resp.on_hover_text("Show fullscreen this camera").clicked() {
                        actions.push(Action::SideViewFullscreen(button.side_view));
                    }
                });
        }
    }

    pub(super) fn home(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        fade: f32,
        actions: &mut Vec<Action>,
    ) {
        egui::Area::new(Id::unique("home"))
            .fixed_pos(pos2(
                screen.left() + style::GUTTER,
                screen.top() + 12.0 - 6.0 * (1.0 - fade),
            ))
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(fade);
                let f = font(13.0, Weight::Semibold);
                let icon_only = screen.width() <= HOME_ICON_ONLY_MAX_WIDTH;
                let size = if icon_only {
                    vec2(9.0 + 15.0 + 9.0, 33.0)
                } else {
                    vec2(11.0 + 15.0 + 7.0 + text_width(ui, "Home", &f) + 14.0, 32.0)
                };
                let (rect, r) = ui.allocate_exact_size(size, Sense::CLICK);
                let fill = if r.hovered() {
                    style::PANEL
                } else {
                    style::GLASS
                };
                glass(ui, rect, 16.0, fill);
                let icon = if icon_only {
                    Rect::from_center_size(rect.center(), vec2(15.0, 15.0))
                } else {
                    Rect::from_min_size(rect.min + vec2(11.0, 8.5), vec2(15.0, 15.0))
                };
                self.icons.paint(ui, Icon::Home, icon, style::TEXT);
                if !icon_only {
                    ui.painter().text(
                        pos2(rect.left() + 33.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        "Home",
                        f,
                        style::TEXT,
                    );
                }
                widgets::probe(ui, || "button:home".to_owned(), rect, None);
                if r.clicked() && fade > 0.5 {
                    actions.push(Action::Home);
                    self.close_for_home();
                }
                r.on_hover_text("Home: the start page");
            });
    }

    fn close_for_home(&mut self) {
        self.popover = None;
        self.settings_open = false;
        self.picker_open = false;
        self.select_open = None;
        self.leaderboard_open = false;
        self.precision_edit = None;
        self.beat_edit = None;
        self.context_menu = None;
        self.card_pinned = None;
        self.card_open = None;
        self.open_box = true;
        self.focus_field = true;
    }
}
