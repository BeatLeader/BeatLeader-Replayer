use std::str::FromStr;

use egui::{pos2, Id};

use super::custom_model::CustomView;
use super::rows::PaneCtx;
use super::Tab;
use crate::app::custom_models::ModelKind;
use crate::app::reesabers::Scope;
use crate::ui::widgets;
use crate::ui::{ReeScript, Ui};

/// The Notes and Sabers tabs' inner tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubTab {
    #[default]
    Settings,
    ReeSabers,
    Custom,
}

impl SubTab {
    const ALL: [SubTab; 3] = [SubTab::Settings, SubTab::ReeSabers, SubTab::Custom];

    fn id(self) -> &'static str {
        match self {
            SubTab::Settings => "settings",
            SubTab::ReeSabers => "reesabers",
            SubTab::Custom => "custom",
        }
    }
}

#[derive(Debug)]
pub struct UnknownSubTab;

impl FromStr for SubTab {
    type Err = UnknownSubTab;

    fn from_str(id: &str) -> Result<SubTab, UnknownSubTab> {
        SubTab::ALL
            .into_iter()
            .find(|s| s.id() == id)
            .ok_or(UnknownSubTab)
    }
}

/// A tab's choice: a pick stays for the run; until then `auto` may open one, though not while the tab shows (its
/// content would change under the viewer).
#[derive(Default)]
pub(in crate::ui) struct SubTabs {
    current: SubTab,
    picked: bool,
    drawn_frame: Option<u64>,
}

/// The tab's scope of the ReeSabers setup: the tabs with inner tabs.
pub(in crate::ui) fn scope_of(tab: Tab) -> Option<Scope> {
    match tab {
        Tab::Sabers => Some(Scope::Sabers),
        Tab::Notes => Some(Scope::Notes),
        _ => None,
    }
}

pub(super) fn labels(scope: Scope) -> [&'static str; 3] {
    match scope {
        Scope::Sabers => ["Saber settings", "ReeSabers", "Custom model"],
        Scope::Notes => ["Note settings", "ReeSabers", "Custom model"],
    }
}

impl Ui {
    /// The strip, and the inner tab it shows.
    pub(super) fn sub_tab_strip(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        scope: Scope,
    ) -> SubTab {
        let frame = ui.ctx().cumulative_frame_nr();
        let auto_open = cx
            .view
            .reesabers
            .as_ref()
            .is_some_and(|v| v.scope(scope).auto_open);
        let tabs = &mut self.sub_tabs[scope.index()];
        let showing = tabs.drawn_frame.is_some_and(|f| f + 1 >= frame);
        tabs.drawn_frame = Some(frame);
        if auto_open && !tabs.picked && !showing {
            tabs.current = SubTab::ReeSabers;
        }
        let chosen = SubTab::ALL
            .iter()
            .position(|s| *s == tabs.current)
            .unwrap_or(0);
        let (r, c) = widgets::segmented_wrap(
            ui,
            pos2(cx.left + 10.0, *y),
            Id::unique(("sub-tabs", scope.index())),
            &labels(scope),
            chosen,
            true,
            12.0,
            cx.width - 20.0,
        );
        widgets::probe(ui, || format!("subtabs:{}", tabs.current.id()), r, None);
        if let Some(i) = c {
            let sub = SubTab::ALL[i];
            tabs.picked = true;
            if tabs.current != sub {
                tabs.current = sub;
                ui.scroll_to_rect(r, Some(egui::Align::TOP));
            }
        }
        *y = r.bottom() + 2.0;
        tabs.current
    }

    /// The ui-script's `ree:` step, for the shown tab (else the Sabers tab): `inner:<sub>` picks its inner tab, the
    /// others show its ReeSabers.
    pub(crate) fn ree_script(&mut self, script: ReeScript) {
        let scope = scope_of(self.tab).unwrap_or(Scope::Sabers);
        let tabs = &mut self.sub_tabs[scope.index()];
        match script {
            ReeScript::InnerTab(sub) => {
                tabs.current = sub;
                tabs.picked = true;
            }
            step => {
                tabs.current = SubTab::ReeSabers;
                self.reesabers.script(step, scope);
            }
        }
    }

    pub(crate) fn custom_script(&mut self, view: CustomView) {
        let scope = match self.custom.script(view) {
            ModelKind::Saber => Scope::Sabers,
            ModelKind::Note => Scope::Notes,
            ModelKind::Wall => return,
        };
        let tabs = &mut self.sub_tabs[scope.index()];
        tabs.current = SubTab::Custom;
        tabs.picked = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_tab_ids() {
        for s in SubTab::ALL {
            assert_eq!(s.id().parse::<SubTab>().ok(), Some(s));
        }
        assert!("controllers".parse::<SubTab>().is_err());
    }
}
