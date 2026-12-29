use std::time::{Duration, Instant};

use bsr_shell_play::custom_models::beatmods::{self, BrowseQuery, Sort};
use bsr_shell_play::custom_models::{use_buttons, UseButton};
use egui::{pos2, vec2, Align2, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind};

use super::widgets::{button_width, icon_button, small_button, status_line, BUTTON_H};
use crate::app::custom_models::{
    BrowseView, CardView, CustomAction, CustomModelsView, KindView, ModelKind,
};
use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, dropdown, ellipsize, pill, text_width};
use crate::ui::{Action, Ui};

const SEARCH_DELAY: Duration = Duration::from_millis(300);
const CARD_GAP: f32 = 8.0;

impl Ui {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn custom_browse(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        kind_view: &KindView,
        view: &CustomModelsView,
        actions: &mut Vec<Action>,
    ) {
        let kind = kind_view.kind;
        let browse: &BrowseView = &kind_view.browse;
        let browse_action = |query| Action::Custom(CustomAction::Browse(kind, query));
        if browse.cards.is_none() && browse.error.is_empty() && !browse.loading {
            self.custom.search[kind as usize] = browse.query.search.clone();
            actions.push(browse_action(browse.query.clone()));
        }
        let sort_w = 120.0;
        let search_r = Rect::from_min_size(pos2(x, *y), vec2(w - sort_w - 6.0, 28.0));
        let text = &mut self.custom.search[kind as usize];
        let edit = egui::TextEdit::singleline(text)
            .id(Id::unique(("custom-search", kind.id())))
            .font(font(13.0, Weight::Regular))
            .hint_text("Search models, authors or tags")
            .margin(vec2(6.0, 4.0));
        let resp = ui.put(search_r, edit);
        widgets::probe(
            ui,
            || format!("custom:search:{}", kind.id()),
            search_r,
            None,
        );
        if resp.changed() {
            self.custom.search_at[kind as usize] = Some(Instant::now() + SEARCH_DELAY);
        }
        if let Some(at) = self.custom.search_at[kind as usize] {
            if Instant::now() >= at {
                self.custom.search_at[kind as usize] = None;
                actions.push(browse_action(BrowseQuery {
                    search: self.custom.search[kind as usize].clone(),
                    page: 1,
                    ..browse.query.clone()
                }));
            } else {
                ui.ctx().request_repaint_after(at - Instant::now());
            }
        }
        let names: Vec<String> = Sort::ALL.iter().map(|s| s.label().to_owned()).collect();
        let current = Sort::ALL.iter().position(|s| *s == browse.query.sort);
        let sort_r =
            Rect::from_min_size(pos2(search_r.right() + 6.0, *y + 1.0), vec2(sort_w, 26.0));
        if let Some(i) = dropdown(
            &mut self.hsv.open_select,
            ui,
            sort_r,
            &format!("custom:sort:{}", kind.id()),
            &names,
            current,
            true,
        ) {
            actions.push(browse_action(BrowseQuery {
                sort: Sort::ALL[i],
                page: 1,
                ..browse.query.clone()
            }));
        }
        *y += 36.0;
        let platforms = beatmods::platforms(kind);
        let mut chip_rows: Vec<(Vec<String>, bool)> = Vec::new();
        if platforms.len() > 1 {
            chip_rows.push((
                platforms.iter().map(|(_, l)| (*l).to_owned()).collect(),
                true,
            ));
        }
        if !browse.chips.is_empty() {
            chip_rows.push((browse.chips.clone(), false));
        }
        for (chips, platform) in chip_rows {
            let chip_font = font(11.5, Weight::Semibold);
            let mut chip_x = x;
            for (i, chip) in chips.iter().enumerate() {
                let chip_w = text_width(ui, chip, &chip_font) + 18.0;
                if chip_x + chip_w > x + w {
                    chip_x = x;
                    *y += 28.0;
                }
                let r = Rect::from_min_size(pos2(chip_x, *y), vec2(chip_w, 24.0));
                let on = if platform {
                    browse.query.platform == i
                } else {
                    browse.query.tags.contains(chip)
                };
                let resp = pill(
                    ui,
                    r,
                    Id::unique(("custom-chip", kind.id(), platform, i)),
                    chip,
                    on,
                    11.5,
                );
                widgets::probe(ui, || format!("custom:chip:{chip}"), r, Some(on));
                if widgets::activated(&resp) {
                    let mut query = BrowseQuery {
                        page: 1,
                        ..browse.query.clone()
                    };
                    if platform {
                        query.platform = i;
                        query.tags.clear();
                    } else if on {
                        query.tags.retain(|t| t != chip);
                    } else {
                        query.tags.push(chip.clone());
                    }
                    actions.push(browse_action(query));
                }
                chip_x += chip_w + 6.0;
            }
            *y += 32.0;
        }
        if !browse.error.is_empty() {
            status_line(
                ui,
                y,
                x,
                w,
                &browse.error,
                true,
                format!("custom:browseError:{}", browse.error),
            );
        }
        let Some(cards) = &browse.cards else {
            if browse.error.is_empty() {
                status_line(
                    ui,
                    y,
                    x,
                    w,
                    "Loading BeatMods\u{2026}",
                    false,
                    "custom:browseLoading".into(),
                );
            }
            return;
        };
        status_line(
            ui,
            y,
            x,
            w,
            &browse.line,
            false,
            format!("custom:browseLine:{}", browse.line),
        );
        let cols = if ui.ctx().content_rect().width() <= 520.0 {
            1
        } else {
            2
        };
        let card_w = (w - CARD_GAP * (cols - 1) as f32) / cols as f32;
        let buttons = use_buttons(kind);
        for chunk in cards.chunks(cols) {
            let h = card_w + 6.0 + 16.0 + 3.0 + 14.0 + 7.0 + BUTTON_H + 8.0;
            for (i, card) in chunk.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(x + i as f32 * (card_w + CARD_GAP), *y),
                    vec2(card_w, h),
                );
                self.custom_card(ui, r, kind, card, buttons, view, actions);
            }
            *y += h + CARD_GAP;
        }
        if browse.pages > 1 {
            self.custom_pager(ui, y, x, w, browse, &browse_action, actions);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn custom_pager(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        browse: &BrowseView,
        browse_action: &dyn Fn(BrowseQuery) -> Action,
        actions: &mut Vec<Action>,
    ) {
        let label = format!("Page {} of {}", browse.page, browse.pages);
        let label_font = font(12.0, Weight::Regular);
        let label_w = text_width(ui, &label, &label_font);
        let left = x + (w - (32.0 + 8.0 + label_w + 8.0 + 32.0)) / 2.0;
        let prev_r = Rect::from_min_size(pos2(left, *y), vec2(32.0, 32.0));
        if browse.page > 1
            && icon_button(
                ui,
                &mut self.icons,
                prev_r,
                Icon::ArrowLeft,
                "Previous page",
                "prev",
            )
        {
            actions.push(browse_action(BrowseQuery {
                page: browse.page - 1,
                ..browse.query.clone()
            }));
        }
        ui.painter().text(
            pos2(prev_r.right() + 8.0, prev_r.center().y),
            Align2::LEFT_CENTER,
            &label,
            label_font,
            style::DIM,
        );
        let next_r =
            Rect::from_min_size(pos2(prev_r.right() + 16.0 + label_w, *y), vec2(32.0, 32.0));
        if browse.page < browse.pages
            && icon_button(
                ui,
                &mut self.icons,
                next_r,
                Icon::ArrowRight,
                "Next page",
                "next",
            )
        {
            actions.push(browse_action(BrowseQuery {
                page: browse.page + 1,
                ..browse.query.clone()
            }));
        }
        *y += 40.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn custom_card(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        kind: ModelKind,
        card: &CardView,
        buttons: &[UseButton],
        view: &CustomModelsView,
        actions: &mut Vec<Action>,
    ) {
        let radius = 12u8;
        ui.painter()
            .rect_filled(r, radius, rgba(255, 255, 255, 0.05));
        let cover = Rect::from_min_size(r.min, vec2(r.width(), r.width()));
        self.custom.paint_icon(
            ui,
            &mut self.icons,
            cover,
            CornerRadius {
                nw: radius,
                ne: radius,
                sw: 0,
                se: 0,
            },
            kind,
            &card.icon,
            &view.icons,
        );
        ui.painter().rect_stroke(
            r,
            radius,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        if !card.title.is_empty() {
            let _ = ui
                .interact(cover, Id::unique(("custom-card", card.id)), Sense::hover())
                .on_hover_text(card.title.as_str());
        }
        widgets::probe(ui, || format!("custom:card:{}", card.id), r, None);
        let (text_x, text_w) = (r.left() + 8.0, r.width() - 16.0);
        let mut text_y = cover.bottom() + 6.0;
        let name_font = font(12.5, Weight::Semibold);
        ui.painter().text(
            pos2(text_x, text_y + 8.0),
            Align2::LEFT_CENTER,
            ellipsize(ui, &card.name, &name_font, text_w),
            name_font,
            style::TEXT,
        );
        text_y += 19.0;
        let sub_font = font(11.0, Weight::Regular);
        ui.painter().text(
            pos2(text_x, text_y + 7.0),
            Align2::LEFT_CENTER,
            ellipsize(ui, &card.sub, &sub_font, text_w),
            sub_font,
            style::FAINT,
        );
        text_y += 14.0 + 4.0;
        ui.painter().hline(
            r.left() + 8.0..=r.right() - 8.0,
            text_y + 0.5,
            Stroke::new(1.0, style::BORDER),
        );
        text_y += 3.0;
        let mut bx = r.right() - 8.0;
        for (index, button) in buttons.iter().enumerate().rev() {
            let button_w = button_width(ui, button.label);
            bx -= button_w;
            let button_r = Rect::from_min_size(pos2(bx, text_y), vec2(button_w, BUTTON_H));
            bx -= 3.0;
            let on = card.active.get(index).copied().unwrap_or(false);
            let tip = card.refusal.as_deref().unwrap_or(button.title);
            let id = format!("useCard:{}:{}", card.id, button.label);
            if small_button(
                ui,
                button_r,
                &id,
                button.label,
                on,
                card.refusal.is_some(),
                tip,
            ) {
                actions.push(Action::Custom(CustomAction::Use {
                    kind,
                    button: index,
                    source: card.source.clone(),
                }));
            }
        }
        let link_r = Rect::from_min_size(pos2(r.left() + 4.0, text_y), vec2(BUTTON_H, BUTTON_H));
        if link_r.right() + 3.0 <= bx
            && icon_button(
                ui,
                &mut self.icons,
                link_r,
                Icon::UpRightFromSquare,
                "Open on BeatMods",
                &format!("page:card:{}", card.id),
            )
        {
            actions.push(Action::OpenUrl(card.page.clone()));
        }
    }
}
