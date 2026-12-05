use bsr_shell_core::json::Json;
use bsr_shell_core::settings::{Holder, Settings};
use bsr_shell_play::mapview::EnvironmentEffects;
use egui::{pos2, vec2, Id, Rect, Sense};

use super::BarRow;
use crate::ui::icons::Icon;
use crate::ui::style;
use crate::ui::widgets;
use crate::ui::{settings::Tab, Action, Ui};

const KEY: &str = "environmentEffects";
const HELD_OPACITY: f32 = 0.6;

impl Ui {
    /// All effects / No effects, left of the settings button.
    pub(super) fn effects_button(
        &mut self,
        ui: &egui::Ui,
        row: &BarRow,
        rx: &mut f32,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let value = s
            .get(KEY)
            .and_then(Json::as_str)
            .and_then(|v| v.parse::<EnvironmentEffects>().ok());
        let state = self
            .effects
            .state(value, s.holder(KEY) == Some(Holder::Map));
        let size = row.button;
        let rect = Rect::from_min_size(pos2(*rx - size, row.cy - size / 2.0), vec2(size, size));
        *rx -= size + 4.0;
        let response = ui
            .interact(rect, Id::unique("effects"), Sense::CLICK)
            .on_hover_text(state.title());
        widgets::probe(
            ui,
            || format!("button:effects:{}", state.label),
            rect,
            Some(state.on),
        );
        let opacity = if state.next.is_none() {
            HELD_OPACITY
        } else {
            1.0
        };
        let shown = if response.is_pointer_button_down_on() {
            rect.shrink(rect.width() * 0.04)
        } else {
            rect
        };
        if response.hovered() {
            ui.painter()
                .rect_filled(shown, style::RADIUS_S, style::HOVER.gamma_multiply(opacity));
        }
        let color = if state.on { style::TEXT } else { style::DIM };
        self.icons.paint(
            ui,
            if state.on {
                Icon::Lightbulb
            } else {
                Icon::LightbulbSlash
            },
            Rect::from_center_size(shown.center(), vec2(20.0, 20.0)),
            color.gamma_multiply(opacity),
        );
        // A click here doesn't close the settings it opens.
        self.places.panels.push(rect);
        if response.clicked() {
            match state.next {
                Some(next) => actions.push(Action::Set(KEY.into(), Json::str(next.as_str()))),
                None => self.open_settings_at(Tab::Environment, None),
            }
        }
    }
}
