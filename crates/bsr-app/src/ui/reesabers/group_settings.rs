use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, Group, Input};
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::controls::{button, toggle, two_places};
use super::ReeUi;
use crate::app::reesabers::{ReeAction, ReeView};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, dropdown, range};
use crate::ui::Action;

const VISIBILITY_ADVANCED: u8 = 1;
// hmd / desktop / reflections pick the layer in Simple mode only
const SIMPLE_MODE_LAYER_FLAGS: [&str; 3] = ["hmd", "desktop", "reflections"];
/// CameraUtils VisibilityLayer: the layers a visibility override can name.
const LAYERS: [&str; 32] = [
    "Default",
    "TransparentFX",
    "Ignore raycast",
    "Third person",
    "Water",
    "UI",
    "First person",
    "HMD only",
    "Note",
    "Note debris",
    "Avatar",
    "Obstacle",
    "Saber",
    "Neon light",
    "Environment",
    "Grab pass texture",
    "Cut effect particles",
    "Screen displacement",
    "Desktop only",
    "Non-reflected particles",
    "Environment physics",
    "Always visible",
    "Event",
    "Desktop only and reflected",
    "HMD only and reflected",
    "Fix MR alpha",
    "Always visible and reflected",
    "Don't show in external MR camera",
    "Players place",
    "Skybox",
    "MR foreground clip plane",
    "Reserved",
];

impl ReeUi {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn settings(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        key: &'static str,
        i: usize,
        actions: &mut Vec<Action>,
    ) {
        let g = v.mine.list(key)[i].clone();
        let write = |f: &dyn Fn(&mut Group)| {
            let mut next = v.mine.clone();
            if let Some(g) = rs::list_index(key).and_then(|l| next.lists[l].get_mut(i)) {
                f(g);
            }
            Action::Ree(ReeAction::Mine(next))
        };
        let sel_w = (w * 0.5).min(220.0);
        let select_row = |ui: &egui::Ui,
                          open: &mut Option<String>,
                          y: &mut f32,
                          label: &str,
                          tip: &str,
                          id: &str,
                          options: &[String],
                          current: usize|
         -> Option<usize> {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
            widgets::row(ui, r, label);
            if !tip.is_empty() {
                let _ = ui
                    .interact(
                        Rect::from_min_size(r.min, vec2(w - sel_w - 14.0, 32.0)),
                        Id::unique(("ree-row-tip", id)),
                        Sense::hover(),
                    )
                    .on_hover_text(tip);
            }
            let sr = Rect::from_min_size(
                pos2(r.right() - 10.0 - sel_w, r.center().y - 13.0),
                vec2(sel_w, 26.0),
            );
            *y += 34.0;
            dropdown(
                open,
                ui,
                sr,
                &format!("ree:{id}"),
                options,
                Some(current),
                true,
            )
        };
        let sub = |ui: &egui::Ui, y: &mut f32, t: &str| {
            *y += 4.0;
            ui.painter().text(
                pos2(x + 2.0, *y),
                Align2::LEFT_TOP,
                t,
                font(11.5, Weight::Semibold),
                style::DIM,
            );
            *y += 18.0;
        };
        let id = |k: &str| format!("{key}:{i}:{k}");
        let files: Vec<&crate::app::reesabers::FileView> = v
            .record(g.preset_id)
            .map(|p| {
                let cat = rs::list_of(key).map(rs::SetupList::category);
                p.files
                    .iter()
                    .filter(|f| {
                        cat.is_some_and(|c| f.root_type.is_some_and(|r| c.roots.contains(&r)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if files.len() > 1 {
            let options: Vec<String> = files
                .iter()
                .map(|f| {
                    format!(
                        "{} ({})",
                        f.name,
                        f.root_type
                            .and_then(|r| rs::ROOT_NAMES.get(r as usize))
                            .copied()
                            .unwrap_or("?")
                    )
                })
                .collect();
            let cur = files.iter().position(|f| f.id == g.file_id).unwrap_or(0);
            if let Some(k) = select_row(
                ui,
                open,
                y,
                "File",
                "Which of the preset's files this group uses.",
                &id("file"),
                &options,
                cur,
            ) {
                let fid = files[k].id;
                actions.push(write(&|g| g.file_id = fid));
            }
        }
        sub(ui, y, "Color");
        let types: Vec<String> = rs::COLOR_TYPES.iter().map(|t| (*t).to_owned()).collect();
        if let Some(k) = select_row(
            ui,
            open,
            y,
            "Color mode",
            "Original keeps the preset's colors; Notes color takes the notes' colors.",
            &id("type"),
            &types,
            g.color.kind as usize,
        ) {
            actions.push(write(&|g| g.color.kind = k as u8));
        }
        for spec in rs::COLOR_INPUTS
            .iter()
            .filter(|s| s.types.is_none_or(|t| t.contains(&g.color.kind)))
        {
            let value = match spec.key {
                "fakeGlowMultiplier" => g.color.fake_glow_multiplier,
                "hue" => g.color.hue,
                "saturation" => g.color.saturation,
                "value" => g.color.value,
                _ => g.color.hue_shift_per_second,
            };
            if let Some(nv) = self.number(ui, y, x, w, spec, value, &id(spec.key)) {
                let k = spec.key;
                actions.push(write(&|g| match k {
                    "fakeGlowMultiplier" => g.color.fake_glow_multiplier = nv,
                    "hue" => g.color.hue = nv,
                    "saturation" => g.color.saturation = nv,
                    "value" => g.color.value = nv,
                    _ => g.color.hue_shift_per_second = nv,
                }));
            }
        }
        if g.color.kind == rs::NOTES_COLOR {
            let sources: Vec<String> = rs::COLOR_SOURCES.iter().map(|t| (*t).to_owned()).collect();
            if let Some(k) = select_row(
                ui,
                open,
                y,
                "Color from",
                "Which hand's notes color the group takes.",
                &id("source"),
                &sources,
                g.color.color_source as usize,
            ) {
                actions.push(write(&|g| g.color.color_source = k as u8));
            }
        }
        sub(ui, y, "Tweaks");
        for (k, spec) in rs::TWEAK_INPUTS.iter().enumerate() {
            if let Some(nv) = self.number(ui, y, x, w, spec, g.tweaks.0[k], &id(spec.key)) {
                actions.push(write(&|g| g.tweaks.0[k] = nv));
            }
        }
        if toggle(ui, y, x, w, "Ignore smoothing", g.ignore_smoothing, &id("smoothing"), "In the game the group follows the hand without the mod's saber smoothing. The viewer has no smoothing, so it changes nothing here.") {
            let on = !g.ignore_smoothing;
            actions.push(write(&|g| g.ignore_smoothing = on));
        }
        sub(ui, y, "Visibility");
        let modes = vec!["Simple".to_owned(), "Advanced".to_owned()];
        if let Some(k) = select_row(
            ui,
            open,
            y,
            "Mode",
            "Simple: where the group shows; Advanced: the one Unity layer it is drawn on.",
            &id("mode"),
            &modes,
            g.visibility.mode as usize,
        ) {
            actions.push(write(&|g| g.visibility.mode = k as u8));
        }
        if g.visibility.mode == VISIBILITY_ADVANCED {
            let layers: Vec<String> = std::iter::once("Saber (default)".to_owned())
                .chain(LAYERS.iter().enumerate().map(|(n, l)| format!("{n} {l}")))
                .collect();
            let cur = g.visibility.layer_override.map_or(0, |l| l as usize + 1);
            if let Some(k) = select_row(
                ui,
                open,
                y,
                "Layer",
                "The layer the group is drawn on.",
                &id("layer"),
                &layers,
                cur,
            ) {
                actions.push(write(&|g| {
                    g.visibility.layer_override = if k == 0 { None } else { Some((k - 1) as u8) }
                }));
            }
        }
        for (flag, label) in rs::VISIBILITY_FLAGS {
            if g.visibility.mode == VISIBILITY_ADVANCED && SIMPLE_MODE_LAYER_FLAGS.contains(&flag) {
                continue;
            }
            let on = match flag {
                "hmd" => g.visibility.hmd,
                "desktop" => g.visibility.desktop,
                "reflections" => g.visibility.reflections,
                "inGame" => g.visibility.in_game,
                "inMenu" => g.visibility.in_menu,
                "inVR" => g.visibility.in_vr,
                _ => g.visibility.in_fpfc,
            };
            if toggle(ui, y, x, w, label, on, &id(flag), "") {
                actions.push(write(&|g| {
                    let v = &mut g.visibility;
                    let slot = match flag {
                        "hmd" => &mut v.hmd,
                        "desktop" => &mut v.desktop,
                        "reflections" => &mut v.reflections,
                        "inGame" => &mut v.in_game,
                        "inMenu" => &mut v.in_menu,
                        "inVR" => &mut v.in_vr,
                        _ => &mut v.in_fpfc,
                    };
                    *slot = !on;
                }));
            }
        }
        *y += 4.0;
        let (r, reset) = button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::RotateRight),
            "Reset settings",
            &id("reset"),
            true,
        );
        if reset {
            let (p, f) = (g.preset_id, g.file_id);
            if let Some(fresh) = Group::new(&Json::Num(p), &Json::Num(f)) {
                actions.push(write(&|g| *g = fresh.clone()));
            }
        }
        let list = rs::list_of(key).unwrap();
        let cat = list.category();
        if cat.lists.len() == 2 && ["sabers", "notes", "controllers", "menu"].contains(&cat.id) {
            let other = cat.lists.iter().copied().find(|k| *k != key).unwrap();
            let room = v.mine.list(other).len() < rs::MAX_GROUPS;
            let (br, copy) = button(
                ui,
                icons,
                r.right() + 6.0,
                *y,
                Some(Icon::Copy),
                "Copy to the other hand",
                &id("mirror"),
                room,
            );
            let _ = ui
                .interact(br, Id::unique(("ree-mirror-tip", key, i)), Sense::hover())
                .on_hover_text(if room {
                    "Put this group on the other hand too.".to_owned()
                } else {
                    format!(
                        "{} already has {} groups.",
                        rs::list_of(other).unwrap().name,
                        rs::MAX_GROUPS
                    )
                });
            if copy {
                let mut next = v.mine.clone();
                if let Some(o) = rs::list_index(other) {
                    next.lists[o].push(g.clone());
                }
                actions.push(Action::Ree(ReeAction::Mine(next)));
            }
        }
        *y += 40.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn number(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        spec: &Input,
        value: f64,
        id: &str,
    ) -> Option<f64> {
        let k = if spec.percent { 100.0 } else { 1.0 };
        let [lo, hi] = spec.field;
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
        widgets::row(ui, r, spec.label);
        *y += 34.0;
        let fw = 58.0;
        let unit = if spec.percent { 14.0 } else { 0.0 };
        let fr = Rect::from_min_size(
            pos2(r.right() - 10.0 - unit - fw, r.center().y - 12.0),
            vec2(fw, 24.0),
        );
        let sw = (w * 0.42).min(200.0);
        let sr = Rect::from_min_size(
            pos2(fr.left() - 10.0 - sw, r.center().y - 12.0),
            vec2(sw, 24.0),
        );
        let (smin, smax) = (spec.slider[0].min(value) * k, spec.slider[1].max(value) * k);
        let step = if spec.percent { 1.0 } else { 0.01 };
        widgets::probe(ui, || format!("ree:range:{id}"), sr, None);
        let mut out = range(
            ui,
            sr,
            Id::unique(("ree-range", id)),
            value * k,
            smin,
            smax,
            step,
        )
        .map(|nv| (nv / k).clamp(lo, hi));
        let fid = Id::unique(("ree-num", id));
        let shown = if spec.percent {
            js_number((value * k + 0.5).floor())
        } else {
            two_places(value)
        };
        let focused = ui.memory(|m| m.has_focus(fid));
        let mut text = if focused {
            self.typed_numbers
                .get(id)
                .cloned()
                .unwrap_or_else(|| shown.clone())
        } else {
            shown
        };
        let te = egui::TextEdit::singleline(&mut text)
            .id(fid)
            .font(font(12.5, Weight::Regular))
            .text_color(style::TEXT)
            .margin(vec2(6.0, 4.0))
            .align(Align2::RIGHT_CENTER);
        let resp = ui.put(fr, te);
        widgets::probe(ui, || format!("ree:number:{id}"), fr, None);
        self.typed_numbers.insert(id.to_owned(), text.clone());
        if resp.lost_focus() {
            self.typed_numbers.remove(id);
            let n = bsr_shell_hud::hsvedit::to_number(Some(&Json::Str(text)));
            if n.is_finite() {
                let nv = (n / k).clamp(lo, hi);
                if nv != value {
                    out = Some(nv);
                }
            }
        }
        if spec.percent {
            ui.painter().text(
                pos2(r.right() - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                "%",
                font(12.0, Weight::Regular),
                style::DIM,
            );
        }
        out
    }
}
