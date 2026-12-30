use bsr_shell_core::json::Json;
use bsr_shell_core::settings::trails::{trail_type_row, TRAIL_TYPE};
use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use super::panes::{self, Control, Item};
use crate::ui::focus;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets;
use crate::ui::Action;

fn defaults_obj() -> &'static bsr_shell_core::json::Object {
    static D: std::sync::OnceLock<bsr_shell_core::json::Object> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        bsr_shell_core::settings::panel_defaults(bsr_shell_core::settings::Device::DESKTOP)
    })
}

/// A value as compared: ranges store their input's string, the defaults numbers; colours in any case.
fn reset_norm(v: Option<&Json>) -> String {
    match v {
        None => "undefined".into(),
        Some(Json::Str(s)) => {
            let hex =
                s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit());
            if hex {
                s.to_lowercase()
            } else if let Some(n) = s.trim().parse::<f64>().ok().filter(|n| n.is_finite()) {
                bsr_shell_core::number::js_number(n)
            } else {
                s.clone()
            }
        }
        Some(j @ (Json::Obj(_) | Json::Arr(_))) => j.stringify(),
        Some(j) => j.to_js_string(),
    }
}

pub(super) fn reset_changed(s: &Settings, key: &str) -> bool {
    let Some(d) = bsr_shell_core::json::obj_get(defaults_obj(), key) else {
        return false;
    };
    let v = if s.holder(key) == Some(bsr_shell_core::settings::Holder::Page) {
        s.get(key)
    } else {
        s.user_value(key)
    };
    reset_norm(v) != reset_norm(Some(d))
}

/// A key's default as the reset writes it (a range's as its input's string, as the slider stores it).
pub(super) fn reset_value(key: &str) -> Json {
    let d = bsr_shell_core::json::obj_get(defaults_obj(), key)
        .cloned()
        .unwrap_or(Json::Null);
    let range = panes::panes()
        .iter()
        .flat_map(|p| p.items.iter().chain(&p.custom))
        .any(|i| matches!(i, Item::Row { controls, .. } if controls.iter().any(|c| matches!(c, Control::Range { key: k, .. } if *k == key))));
    match (&d, range) {
        (Json::Num(n), true) => Json::Str(bsr_shell_core::number::js_number(*n)),
        _ => d,
    }
}

pub(super) fn control_keys(c: &Control, s: &Settings) -> Vec<String> {
    match c {
        Control::Select {
            key: TRAIL_TYPE, ..
        } => trail_type_row(&|k| s.get(k).cloned())
            .keys
            .iter()
            .map(|k| (*k).to_owned())
            .collect(),
        Control::Check(k) | Control::Color(k) => vec![(*k).to_owned()],
        Control::Range { key, .. } | Control::Select { key, .. } => {
            vec![(*key).to_owned()]
        }
        Control::HighlightPaint { key, .. } => vec![
            (*key).to_owned(),
            format!("{key}Color"),
            format!("{key}Gradient"),
        ],
        Control::JumpDistance => Vec::new(),
    }
    .into_iter()
    .filter(|k| bsr_shell_core::json::obj_get(defaults_obj(), k).is_some())
    .collect()
}

pub(super) fn row_reset(
    ui: &egui::Ui,
    label: Rect,
    keys: &[&str],
    s: &Settings,
    actions: &mut Vec<Action>,
) {
    row_reset_to(ui, label, keys, None, s, actions);
}

pub(super) fn row_reset_to(
    ui: &egui::Ui,
    label: Rect,
    keys: &[&str],
    shown: Option<&str>,
    s: &Settings,
    actions: &mut Vec<Action>,
) {
    let changed: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|k| reset_changed(s, k))
        .collect();
    if changed.is_empty() {
        return;
    }
    let defaults: Vec<String> = changed
        .iter()
        .map(|k| reset_value(k).to_js_string())
        .collect();
    let shown = shown.map_or_else(|| defaults.join(", "), str::to_owned);
    if reset_button(ui, label, changed[0], &shown) {
        for k in changed {
            actions.push(Action::Set(k.to_owned(), reset_value(k)));
        }
    }
}

pub(super) fn reset_button(ui: &egui::Ui, label: Rect, name: &str, default: &str) -> bool {
    let r = Rect::from_min_size(
        pos2(label.right() + 2.0, label.center().y - 10.0),
        vec2(20.0, 20.0),
    );
    let resp = ui
        .interact(r, Id::unique(("row-reset", name)), Sense::CLICK)
        .on_hover_text(format!("Reset to default ({default})"));
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, rgba(232, 49, 125, 0.3));
    }
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        "\u{21ba}",
        font(13.0, Weight::Regular),
        if resp.hovered() {
            Color32::WHITE
        } else {
            style::FAINT
        },
    );
    widgets::probe(ui, || format!("reset:{name}"), r, None);
    let keys = focus::item(ui, resp.id, r, 6.0, resp.clicked());
    resp.clicked() || keys.activate()
}
