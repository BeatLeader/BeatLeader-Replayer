mod browse;
mod in_use;
mod mine;
mod profile;
mod widgets;

use std::collections::HashMap;
use std::str::FromStr;
use std::time::Instant;

use egui::{pos2, Id};

use super::rows::PaneCtx;
use crate::app::custom_models::{CustomAction, ModelKind};
use crate::ui::style;
use crate::ui::widgets::{hint, segmented};
use crate::ui::{Action, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Editing {
    New,
    Rename,
    Delete,
}

#[derive(Default)]
pub(in crate::ui) struct CustomUi {
    browsing: [bool; 3],
    search: [String; 3],
    search_at: [Option<Instant>; 3],
    url: [String; 3],
    editing: Option<Editing>,
    draft: String,
    draft_error: String,
    icons: HashMap<String, (Option<egui::TextureHandle>, u64)>,
    swept: u64,
}

#[derive(Clone, Debug)]
pub(crate) enum CustomScript {
    Action(CustomAction),
    View(CustomView),
}

#[derive(Clone, Debug)]
pub(crate) enum CustomView {
    Browse(ModelKind),
    Mine(ModelKind),
    Search(ModelKind, String),
}

#[derive(Debug)]
pub(crate) struct UnknownCustomScript;

impl FromStr for CustomScript {
    type Err = UnknownCustomScript;

    fn from_str(arg: &str) -> Result<CustomScript, UnknownCustomScript> {
        if let Some(action) = CustomAction::script(arg) {
            return Ok(CustomScript::Action(action));
        }
        let mut parts = arg.splitn(3, ':');
        let view = parts.next().unwrap_or_default();
        let kind = parts
            .next()
            .and_then(|kind| kind.parse::<ModelKind>().ok())
            .ok_or(UnknownCustomScript)?;
        Ok(CustomScript::View(match view {
            "browse" => CustomView::Browse(kind),
            "mine" => CustomView::Mine(kind),
            "search" => CustomView::Search(kind, parts.next().unwrap_or_default().to_owned()),
            _ => return Err(UnknownCustomScript),
        }))
    }
}

impl CustomUi {
    pub(in crate::ui) fn script(&mut self, view: CustomView) -> ModelKind {
        match view {
            CustomView::Browse(kind) => {
                self.browsing[kind as usize] = true;
                kind
            }
            CustomView::Mine(kind) => {
                self.browsing[kind as usize] = false;
                kind
            }
            CustomView::Search(kind, text) => {
                let index = kind as usize;
                self.browsing[index] = true;
                self.search[index] = text;
                self.search_at[index] = Some(Instant::now());
                kind
            }
        }
    }
}

impl Ui {
    pub(super) fn custom_model(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        kind: ModelKind,
        text: &str,
        actions: &mut Vec<Action>,
    ) {
        let x = cx.left + 10.0;
        let w = cx.width - 20.0;
        if let Some(view) = cx.view.custom_models.clone() {
            if let Some(kind_view) = view.kind(kind) {
                self.custom_profile_row(ui, y, cx, &view, actions);
                self.custom_in_use(ui, y, cx, kind_view, &view, actions);
                *y += 8.0;
                let browsing = self.custom.browsing[kind as usize];
                let (_, clicked) = segmented(
                    ui,
                    pos2(x, *y),
                    Id::unique(("custom-views", kind.id())),
                    &["My models", "Browse BeatMods"],
                    usize::from(browsing),
                    false,
                    12.0,
                );
                if let Some(i) = clicked {
                    self.custom.browsing[kind as usize] = i == 1;
                }
                *y += 38.0;
                if browsing {
                    self.custom_browse(ui, y, x, w, kind_view, &view, actions);
                } else {
                    self.custom_mine(ui, y, x, w, kind_view, &view, actions);
                }
            }
        }
        *y += hint(ui, pos2(x, *y + 4.0), w, text, style::FAINT) + 12.0;
    }
}
