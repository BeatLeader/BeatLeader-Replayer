use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2};

use super::panes::{self, Item};
use super::rows::PaneCtx;
use super::{tabs, Tab};
use crate::ui::style;
use crate::ui::widgets;
use crate::ui::{Action, Ui, View};

pub(super) fn tab_items(tab: Tab) -> Option<&'static [Item]> {
    if tab.is_hand_built() {
        return Some(panes::hand_built(tab));
    }
    tabs()
        .into_iter()
        .find(|(t, _)| *t == tab)
        .map(|(_, pane)| pane.items.as_slice())
}

impl Ui {
    pub(super) fn pane(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        widgets::probe(ui, || "pane".to_owned(), ui.clip_rect(), None);
        let cx = PaneCtx {
            left: ui.cursor().left(),
            width: ui.available_width(),
            view,
            s,
        };
        let mut y = ui.cursor().top() + 4.0;
        self.pane_ms = view.map_settings.clone();
        self.pane_tab = self.tab;
        self.pane_logged_in = view.account.player.is_some();
        if self
            .search_hits
            .as_ref()
            .is_some_and(|hits| !hits.has_tab(self.tab))
        {
            y += widgets::hint(
                ui,
                pos2(cx.left + 10.0, y + 8.0),
                cx.width - 20.0,
                &format!(
                    "No settings match \u{201c}{}\u{201d}.",
                    self.settings_search.trim()
                ),
                style::FAINT,
            ) + 14.0;
        } else if self.tab == Tab::Files {
            self.files_tab(ui, &mut y, cx, actions);
        } else if self.tab == Tab::Account {
            self.account_tab(ui, &mut y, cx, actions);
        } else if self.tab == Tab::Rendering {
            self.rendering_tab(ui, &mut y, cx, actions);
        } else {
            let Some(items) = tab_items(self.tab) else {
                return;
            };
            self.markup_tab(ui, &mut y, cx, items, actions);
        }
        let used = y - ui.cursor().top() + 12.0;
        ui.allocate_space(vec2(cx.width, used.max(0.0)));
    }
}
