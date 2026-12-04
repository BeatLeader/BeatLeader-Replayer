use bsr_shell_core::json::Json;
use egui::{pos2, vec2, Id, Rect, Sense};

use super::rows::{control_rect, PaneCtx};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, pill, row, switch, text_width};
use crate::ui::Action;

/// (group, title)
const GROUPS: [(&str, &str); 3] = [
    ("lights", "Lights"),
    ("objects", "Objects"),
    ("atmosphere", "Atmosphere"),
];
const ENV_PARTS_KEY: &str = "envParts";

/// The environment's parts by group, a group's switch on while any of its parts shows. envParts keeps the hidden keys
/// per pack, as the page's object: the pack's entry in place, a new one last, none while every part shows.
pub(super) fn environment_parts(
    ui: &egui::Ui,
    y: &mut f32,
    cx: PaneCtx,
    actions: &mut Vec<Action>,
) {
    let view = cx.view;
    let Some(pack) = view.env_pack.clone().filter(|_| !view.env_parts.is_empty()) else {
        *y += hint(
            ui,
            pos2(cx.left + 10.0, *y),
            cx.width - 20.0,
            "The loaded environment’s parts show here.",
            style::FAINT,
        ) + 6.0;
        return;
    };
    let mut map = match cx.s.get(ENV_PARTS_KEY) {
        Some(Json::Obj(o)) => o.clone(),
        _ => Vec::new(),
    };
    let mut hidden: Vec<String> = map
        .iter()
        .find(|(k, _)| *k == pack)
        .and_then(|(_, v)| {
            if let Json::Arr(a) = v {
                Some(a.iter().map(Json::to_js_string).collect())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let mut changed = show_hide_all(ui, y, cx, &mut hidden);
    for (group, title) in GROUPS {
        changed |= group_rows(ui, y, cx, group, title, &mut hidden);
    }
    if !changed {
        return;
    }
    hidden.sort();
    hidden.dedup();
    let list = Json::Arr(hidden.iter().map(|k| Json::str(k)).collect());
    match map.iter().position(|(k, _)| *k == pack) {
        Some(i) if hidden.is_empty() => {
            map.remove(i);
        }
        Some(i) => map[i].1 = list,
        None if !hidden.is_empty() => map.push((pack, list)),
        None => {}
    }
    actions.push(Action::Set(ENV_PARTS_KEY.into(), Json::Obj(map)));
}

fn show_hide_all(ui: &egui::Ui, y: &mut f32, cx: PaneCtx, hidden: &mut Vec<String>) -> bool {
    let parts = &cx.view.env_parts;
    let f = font(12.0, Weight::Regular);
    let mut x = cx.left + 10.0;
    let mut changed = false;
    for (label, hide) in [("Show all", false), ("Hide all", true)] {
        let bw = text_width(ui, label, &f) + 20.0;
        let br = Rect::from_min_size(pos2(x, *y), vec2(bw, 26.0));
        if widgets::activated(&pill(
            ui,
            br,
            Id::unique("env-parts-all").with(label),
            label,
            false,
            12.0,
        )) {
            hidden.retain(|k| hide && !parts.iter().any(|p| p.0 == *k));
            if hide {
                hidden.extend(parts.iter().map(|p| p.0.clone()));
            }
            changed = true;
        }
        x = br.right() + 6.0;
    }
    *y += 32.0;
    changed
}

fn group_rows(
    ui: &egui::Ui,
    y: &mut f32,
    cx: PaneCtx,
    group: &str,
    title: &str,
    hidden: &mut Vec<String>,
) -> bool {
    let parts: Vec<&(String, String, String)> =
        cx.view.env_parts.iter().filter(|p| p.2 == group).collect();
    if parts.is_empty() {
        return false;
    }
    let mut changed = false;
    let shown = parts.iter().filter(|p| !hidden.contains(&p.0)).count();
    let r = cx.row_rect(y);
    let label = if shown > 0 && shown < parts.len() {
        format!("{title} (some hidden)")
    } else {
        title.to_owned()
    };
    row(ui, r, &label);
    let response = ui.interact(r, Id::unique("env-group").with(group), Sense::CLICK);
    let sw = switch(
        ui,
        control_rect(r, 38.0),
        Id::unique("env-group-switch").with(group),
        shown > 0,
    );
    widgets::probe(
        ui,
        || format!("switch:envGroup:{group}"),
        control_rect(r, 38.0),
        Some(shown > 0),
    );
    if response.clicked() || sw.clicked() {
        hidden.retain(|k| !parts.iter().any(|p| p.0 == *k));
        if shown > 0 {
            hidden.extend(parts.iter().map(|p| p.0.clone()));
        }
        changed = true;
    }
    for p in parts {
        let on = !hidden.contains(&p.0);
        let r = cx.row_rect(y);
        row(
            ui,
            Rect::from_min_max(pos2(r.left() + 14.0, r.top()), r.max),
            &p.1,
        );
        let response = ui.interact(r, Id::unique("env-part").with(&p.0), Sense::CLICK);
        let sw = switch(
            ui,
            control_rect(r, 38.0),
            Id::unique("env-part-switch").with(&p.0),
            on,
        );
        widgets::probe(
            ui,
            || format!("switch:envPart:{}", p.0),
            control_rect(r, 38.0),
            Some(on),
        );
        if response.clicked() || sw.clicked() {
            if on {
                hidden.push(p.0.clone());
            } else {
                hidden.retain(|k| *k != p.0);
            }
            changed = true;
        }
    }
    changed
}
