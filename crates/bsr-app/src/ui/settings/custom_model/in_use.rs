use egui::{pos2, vec2, CornerRadius, Id, Rect, Sense};

use super::widgets::{icon_button, subhead, ERROR};
use super::PaneCtx;
use crate::app::custom_models::{CustomAction, CustomModelsView, KindView};
use crate::ui::icons::Icon;
use crate::ui::style;
use crate::ui::widgets::{self, dropdown, hint, row};
use crate::ui::{Action, Ui};

impl Ui {
    pub(super) fn custom_in_use(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        kind_view: &KindView,
        view: &CustomModelsView,
        actions: &mut Vec<Action>,
    ) {
        let x = cx.left + 10.0;
        let w = cx.width - 20.0;
        subhead(ui, y, x, "In use");
        for part_row in &kind_view.parts {
            let part = part_row.view.part;
            let r = cx.row_rect(y);
            row(ui, r, part.label());
            let select_w = (cx.width * 0.55).min(240.0);
            let _ = ui
                .interact(
                    Rect::from_min_size(r.min, vec2(r.width() - select_w - 14.0, r.height())),
                    Id::unique(("custom-part-tip", part.id())),
                    Sense::hover(),
                )
                .on_hover_text(part.title());
            let labels: Vec<String> = part_row.options.iter().map(|o| o.label.clone()).collect();
            let current = part_row
                .options
                .iter()
                .position(|o| o.value == part_row.view.choice);
            let select_r = Rect::from_min_size(
                pos2(r.right() - 10.0 - select_w, r.center().y - 13.0),
                vec2(select_w, 26.0),
            );
            let key = format!("custom:part:{}", part.id());
            if let Some(i) = dropdown(
                &mut self.hsv.open_select,
                ui,
                select_r,
                &key,
                &labels,
                current,
                true,
            ) {
                actions.push(Action::Custom(CustomAction::Choose(
                    part,
                    part_row.options[i].value.clone(),
                )));
            }
            let part_view = &part_row.view;
            if part_view.line.is_empty() {
                continue;
            }
            let mut text_x = x;
            if !part_view.icon.is_empty() {
                let icon_r = Rect::from_min_size(pos2(x, *y), vec2(22.0, 22.0));
                self.custom.paint_icon(
                    ui,
                    &mut self.icons,
                    icon_r,
                    CornerRadius::same(5),
                    kind_view.kind,
                    &part_view.icon,
                    &view.icons,
                );
                text_x += 28.0;
            }
            let colour = if part_view.error { ERROR } else { style::FAINT };
            let link_w = if part_row.page.is_some() { 30.0 } else { 0.0 };
            let h = hint(
                ui,
                pos2(text_x, *y + 4.0),
                x + w - text_x - link_w,
                &part_view.line,
                colour,
            );
            if let Some(page) = &part_row.page {
                if icon_button(
                    ui,
                    &mut self.icons,
                    Rect::from_min_size(pos2(x + w - 24.0, *y - 1.0), vec2(24.0, 24.0)),
                    Icon::UpRightFromSquare,
                    "Open on BeatMods",
                    &format!("page:part:{}", part.id()),
                ) {
                    actions.push(Action::OpenUrl(page.clone()));
                }
            }
            widgets::probe(
                ui,
                || {
                    format!(
                        "custom:line:{}:{}:{}",
                        part.id(),
                        part_view.state.as_str(),
                        part_view.line.chars().take(80).collect::<String>()
                    )
                },
                Rect::from_min_size(pos2(text_x, *y), vec2(x + w - text_x, h + 4.0)),
                Some(part_view.error),
            );
            *y += (h + 8.0).max(if part_view.icon.is_empty() { 0.0 } else { 26.0 });
        }
    }
}
