mod account;
pub(super) mod banner;
mod colors;
mod custom_model;
mod env_parts;
mod files;
mod free_camera;
mod highlight;
mod hint;
mod nav;
mod pane;
mod panes;
mod rendering;
mod reset;
mod rows;
mod search;
mod section;
mod select;
mod special;
mod sub_tabs;
mod tab;
mod toast;

use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

pub(crate) use custom_model::CustomScript;
pub(super) use custom_model::CustomUi;
pub use free_camera::PosePart;
pub(super) use search::Hits;
pub use sub_tabs::SubTab;
pub(super) use sub_tabs::SubTabs;
pub use tab::Tab;
pub(super) use toast::ResetToast;

use crate::ui::focus;
use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, glass};
use crate::ui::{Action, Ui, View};
use tab::tabs;

const PHONE_MAX_W: f32 = 640.0;
const TITLE_H: f32 = 52.0;
const SEARCH_H: f32 = 28.0;

fn panel_rect(screen: Rect, phone: bool) -> Rect {
    let w = if phone {
        screen.width() - 2.0 * style::GUTTER
    } else {
        620f32.min(screen.width() - 2.0 * style::GUTTER)
    };
    let h = if phone {
        560f32.min(screen.height() - style::BAR_H - 32.0).max(200.0)
    } else {
        580f32.min(screen.height() - style::BAR_H - 40.0).max(200.0)
    };
    Rect::from_min_size(
        pos2(
            screen.right() - style::GUTTER - w,
            crate::ui::bar::popup_bottom(screen) - h,
        ),
        vec2(w, h),
    )
}

impl Ui {
    pub(super) fn settings_panel(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let phone = screen.width() <= PHONE_MAX_W;
        let rect = panel_rect(screen, phone);
        self.leave_hidden_tabs(view);
        self.places.panels.push(rect);
        // Not Id::unique("settings"): that is the bar's button, and one id in two layers in a frame trips egui's debug
        // assert (release builds give the button the panel's rect).
        egui::Area::new(Id::unique("settings-panel"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                focus::begin_panel();
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                self.panel_header(ui, rect);
                let banner_h = match view.map_settings.clone() {
                    Some(ms) => {
                        self.map_settings_banner(ui, rect, rect.top() + TITLE_H, &ms, actions)
                    }
                    None => 0.0,
                };
                let tabs_top = rect.top() + TITLE_H + banner_h + 4.0;
                let search = if phone {
                    Rect::from_min_max(
                        pos2(rect.left() + 10.0, tabs_top),
                        pos2(rect.right() - 10.0, tabs_top + SEARCH_H),
                    )
                } else {
                    Rect::from_min_size(pos2(rect.left() + 8.0, tabs_top), vec2(134.0, SEARCH_H))
                };
                self.search_field(ui, search);
                let tabs_top = search.bottom() + 6.0;
                let shown_tabs: Vec<_> = tabs()
                    .into_iter()
                    .filter(|(t, _)| {
                        (*t != Tab::MapView || view.map_view.is_some()) && t.shown_on_map(view)
                    })
                    .collect();
                self.update_search(&shown_tabs);
                let shown_tabs: Vec<_> = shown_tabs
                    .into_iter()
                    .filter(|(t, _)| {
                        self.search_hits
                            .as_ref()
                            .is_none_or(|hits| hits.has_tab(*t))
                    })
                    .collect();
                let pane = if phone {
                    self.tab_strip(ui, rect, tabs_top, &shown_tabs);
                    Rect::from_min_max(
                        pos2(rect.left() + 8.0, tabs_top + 40.0),
                        pos2(rect.right() - 8.0, rect.bottom() - 16.0),
                    )
                } else {
                    self.tab_column(ui, rect, tabs_top, &shown_tabs);
                    Rect::from_min_max(
                        pos2(rect.left() + 154.0, rect.top() + TITLE_H + banner_h),
                        pos2(rect.right() - 12.0, rect.bottom() - 16.0),
                    )
                };
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pane));
                egui::ScrollArea::vertical()
                    .id_salt("settings-pane")
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        self.pane(ui, view, s, actions);
                    });
                self.paint_reset_toast(ui, rect, actions);
                focus::end_panel();
                if focus::tabbed() {
                    self.select_open = None;
                }
            });
    }

    fn leave_hidden_tabs(&mut self, view: &View) {
        if view.map_view.is_none() && self.tab == Tab::MapView {
            self.tab = Tab::Camera;
        }
        for tab in [Tab::Cinema, Tab::Chroma] {
            let on = tab.shown_on_map(view);
            if !on && self.tab == tab {
                self.tab = Tab::Graphics;
                self.tab_to_reopen = Some(tab);
            } else if on && self.tab_to_reopen == Some(tab) {
                self.tab = tab;
                self.tab_to_reopen = None;
            }
        }
    }

    fn panel_header(&mut self, ui: &egui::Ui, rect: Rect) {
        glass(ui, rect, style::RADIUS, style::PANEL);
        ui.painter().text(
            pos2(rect.left() + 18.0, rect.top() + 26.0),
            Align2::LEFT_CENTER,
            "Settings",
            font(15.0, Weight::Bold),
            style::TEXT,
        );
        widgets::probe(ui, || "panel:settings".to_owned(), rect, None);
        let close = Rect::from_min_size(
            pos2(rect.right() - 10.0 - 32.0, rect.top() + 10.0),
            vec2(32.0, 32.0),
        );
        let response = ui.interact(close, Id::unique("settings-close"), Sense::CLICK);
        ui.painter().rect_filled(
            close,
            9.0,
            if response.hovered() {
                style::HOVER
            } else {
                Color32::TRANSPARENT
            },
        );
        self.icons.paint(
            ui,
            Icon::Xmark,
            Rect::from_center_size(close.center(), vec2(16.0, 16.0)),
            style::TEXT,
        );
        if response.clicked() {
            self.settings_open = false;
        }
    }

    fn search_field(&mut self, ui: &mut egui::Ui, r: Rect) {
        ui.painter().rect_filled(r, 9.0, rgba(0, 0, 0, 0.3));
        ui.painter().rect_stroke(
            r,
            9.0,
            Stroke::new(1.0, rgba(255, 255, 255, 0.12)),
            StrokeKind::Inside,
        );
        let lens = pos2(r.left() + 13.0, r.center().y - 1.0);
        let stroke = Stroke::new(1.5, style::FAINT);
        ui.painter().circle_stroke(lens, 4.5, stroke);
        ui.painter()
            .line_segment([lens + vec2(3.2, 3.2), lens + vec2(6.4, 6.4)], stroke);
        let clear_w = if self.settings_search.is_empty() {
            0.0
        } else {
            22.0
        };
        let field = Rect::from_min_max(
            pos2(r.left() + 25.0, r.top()),
            pos2(r.right() - 6.0 - clear_w, r.bottom()),
        );
        let f = font(12.5, Weight::Regular);
        let edit = egui::TextEdit::singleline(&mut self.settings_search)
            .id(Id::unique("settings-search"))
            .frame(egui::Frame::NONE)
            .font(f.clone())
            .text_color(style::TEXT)
            .hint_text(egui::RichText::new("Search").color(style::FAINT).font(f))
            .desired_width(field.width())
            .align(Align2::LEFT_CENTER);
        let response = ui.put(field, edit);
        widgets::probe(ui, || "settings:search".to_owned(), r, None);
        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.settings_search.clear();
        }
        if clear_w > 0.0 {
            let cr = Rect::from_center_size(
                pos2(r.right() - 4.0 - clear_w / 2.0, r.center().y),
                vec2(20.0, 20.0),
            );
            let clear = ui
                .interact(cr, Id::unique("settings-search-clear"), Sense::CLICK)
                .on_hover_text("Clear the search");
            if clear.hovered() {
                ui.painter().rect_filled(cr, 6.0, style::HOVER);
            }
            self.icons.paint(
                ui,
                Icon::Xmark,
                Rect::from_center_size(cr.center(), vec2(11.0, 11.0)),
                style::DIM,
            );
            widgets::probe(ui, || "settings:searchClear".to_owned(), cr, None);
            if clear.clicked() {
                self.settings_search.clear();
            }
        }
    }

    fn update_search(&mut self, shown: &[(Tab, &'static panes::Pane)]) {
        if self.searched == self.settings_search {
            return;
        }
        self.searched = self.settings_search.clone();
        self.search_hits = Hits::find(&self.settings_search).map(std::sync::Arc::new);
        match &self.search_hits {
            Some(hits) if !hits.has_tab(self.tab) => {
                if let Some(first) = hits.first_tab(shown) {
                    self.tab_before_search.get_or_insert(self.tab);
                    self.tab = first;
                    self.select_open = None;
                }
            }
            Some(_) => {}
            None => {
                if let Some(tab) = self.tab_before_search.take() {
                    self.tab = tab;
                }
            }
        }
    }

    fn choose_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.tab_before_search = None;
        self.tab_chosen = true;
        self.tab_to_reopen = None;
        self.select_open = None;
    }
}
