use egui::scroll_area::ScrollBarVisibility;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use super::panes::Pane;
use super::Tab;
use crate::ui::focus;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, text_width};
use crate::ui::Ui;

const STRIP_TAB_H: f32 = 32.0;
const COLUMN_TAB_W: f32 = 134.0;

impl Ui {
    pub(super) fn tab_strip(
        &mut self,
        ui: &mut egui::Ui,
        panel: Rect,
        top: f32,
        tabs: &[(Tab, &'static Pane)],
    ) {
        let strip = Rect::from_min_max(
            pos2(panel.left() + 10.0, top),
            pos2(panel.right() - 10.0, top + 36.0),
        );
        widgets::probe(ui, || "tabs:clip".to_owned(), strip, None);
        let mut strip_ui = ui.new_child(egui::UiBuilder::new().max_rect(strip));
        egui::ScrollArea::horizontal()
            .id_salt("settings-tabs-strip")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(&mut strip_ui, |ui| {
                let mut tx = ui.cursor().left();
                let top = ui.cursor().top();
                let f = font(13.0, Weight::Semibold);
                for (tab, pane) in tabs {
                    let tw = 10.0 + 16.0 + 6.0 + text_width(ui, pane.label, &f) + 10.0;
                    let tr = Rect::from_min_size(pos2(tx, top), vec2(tw, STRIP_TAB_H));
                    tx += tw + 4.0;
                    let response =
                        ui.interact(tr, Id::unique("tab").with(pane.label), Sense::CLICK);
                    let on = self.tab == *tab;
                    widgets::probe(ui, || format!("tab:{}", tab.id()), tr, Some(on));
                    let underline = Rect::from_min_max(pos2(tr.left(), tr.bottom() - 2.0), tr.max);
                    self.paint_tab(
                        ui,
                        tr,
                        pane,
                        on,
                        response.hovered(),
                        underline,
                        tr.left() + 32.0,
                    );
                    if response.clicked() {
                        self.choose_tab(*tab);
                    }
                }
                ui.allocate_space(vec2(tx - ui.cursor().left(), STRIP_TAB_H));
            });
    }

    pub(super) fn tab_column(
        &mut self,
        ui: &mut egui::Ui,
        panel: Rect,
        top: f32,
        tabs: &[(Tab, &'static Pane)],
    ) {
        let column = Rect::from_min_max(
            pos2(panel.left() + 8.0, top),
            pos2(panel.left() + 142.0, panel.bottom() - 12.0),
        );
        let pitch = (column.height() / tabs.len().max(1) as f32).clamp(24.0, 36.0);
        widgets::probe(ui, || "tabs:clip".to_owned(), column, None);
        let mut tabs_ui = ui.new_child(egui::UiBuilder::new().max_rect(column));
        egui::ScrollArea::vertical()
            .id_salt("settings-tabs")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(&mut tabs_ui, |ui| {
                let mut ty = ui.cursor().top();
                for (tab, pane) in tabs {
                    let tr = Rect::from_min_size(
                        pos2(column.left(), ty),
                        vec2(COLUMN_TAB_W, pitch - 2.0),
                    );
                    ty += pitch;
                    let response =
                        ui.interact(tr, Id::unique("tab").with(pane.label), Sense::CLICK);
                    let on = self.tab == *tab;
                    widgets::probe(ui, || format!("tab:{}", tab.id()), tr, Some(on));
                    let side_bar = Rect::from_min_size(tr.min, vec2(3.0, tr.height()));
                    self.paint_tab(
                        ui,
                        tr,
                        pane,
                        on,
                        response.hovered(),
                        side_bar,
                        tr.left() + 36.0,
                    );
                    let keys = focus::item(ui, response.id, tr, 10.0, response.clicked());
                    if response.clicked() || keys.activate() {
                        self.choose_tab(*tab);
                    }
                }
                ui.allocate_space(vec2(COLUMN_TAB_W, pitch * tabs.len() as f32));
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_tab(
        &mut self,
        ui: &egui::Ui,
        tr: Rect,
        pane: &Pane,
        on: bool,
        hovered: bool,
        marker: Rect,
        label_x: f32,
    ) {
        ui.painter().rect_filled(
            tr,
            10.0,
            if on {
                rgba(255, 255, 255, 0.1)
            } else if hovered {
                rgba(255, 255, 255, 0.06)
            } else {
                Color32::TRANSPARENT
            },
        );
        if on {
            ui.painter()
                .with_clip_rect(tr)
                .rect_filled(marker, 0.0, style::ACCENT);
        }
        let fg = if on {
            Color32::WHITE
        } else if hovered {
            style::TEXT
        } else {
            style::DIM
        };
        self.icons.paint(
            ui,
            pane.icon,
            Rect::from_min_size(
                pos2(tr.left() + 10.0, tr.center().y - 8.0),
                vec2(16.0, 16.0),
            ),
            fg,
        );
        ui.painter().text(
            pos2(label_x, tr.center().y),
            Align2::LEFT_CENTER,
            pane.label,
            font(13.0, Weight::Semibold),
            fg,
        );
    }
}
