use bsr_shell_reesabers::{self as rs, EffectMode, EffectSetting, Preferences, VisibilityOf};
use egui::pos2;

use super::controls::{select_row, SelectRow};
use super::group_settings::{visibility_rows, VisibilityRows};
use super::ReeUi;
use crate::app::reesabers::{ReeAction, ReeView};
use crate::ui::style::{self, font, Weight};
use crate::ui::Action;

impl ReeUi {
    /// A category's base game effects the viewer draws (the mod's preferences): their modes, a Custom one's
    /// visibility.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn effects(
        &mut self,
        ui: &mut egui::Ui,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        category: &str,
        actions: &mut Vec<Action>,
    ) {
        if rs::effects_of(category).next().is_none() {
            return;
        }
        ui.painter().text(
            pos2(x + 8.0, *y + 9.0),
            egui::Align2::LEFT_CENTER,
            "Base game effects",
            font(12.5, Weight::Regular),
            style::DIM,
        );
        *y += 22.0;
        let preferences = v.mine.preferences.clone().unwrap_or_default();
        let modes: Vec<String> = EffectMode::ALL
            .iter()
            .map(|mode| mode.name().to_owned())
            .collect();
        for (i, effect) in rs::EFFECTS.iter().enumerate() {
            if !effect.drawn || effect.category != category {
                continue;
            }
            let setting = &preferences.effects[i];
            let write = |edit: &dyn Fn(&mut EffectSetting)| {
                let mut next = v.mine.clone();
                edit(
                    &mut next
                        .preferences
                        .get_or_insert_with(Preferences::default)
                        .effects[i],
                );
                Action::Ree(ReeAction::Mine(next))
            };
            let id = format!("effect:{}", effect.key);
            let picked = select_row(
                ui,
                open,
                y,
                x + 8.0,
                w - 8.0,
                SelectRow {
                    label: effect.name,
                    tip: &rs::effect_title(effect, setting.mode),
                    id: &id,
                    options: &modes,
                    current: setting.mode as usize,
                },
            );
            if let Some(mode) = picked.and_then(EffectMode::from_index) {
                actions.push(write(&|setting| setting.mode = mode));
            }
            if setting.mode == EffectMode::Custom {
                visibility_rows(
                    ui,
                    open,
                    y,
                    x + 16.0,
                    w - 16.0,
                    VisibilityRows {
                        visibility: &setting.visibility,
                        of: VisibilityOf::Effect,
                        what: "Simple: where the effect shows; Advanced: the one Unity layer it is drawn on.",
                        id: &|key| format!("{id}:{key}"),
                        write: &|edit| write(&|setting| edit(&mut setting.visibility)),
                    },
                    actions,
                );
            }
        }
        *y += 4.0;
    }
}
