use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, EffectSetting, Group, Preferences, Source};
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::controls::{button, icon_button, link, select_row};
use super::group_settings::visibility_rows;
use super::{ReeUi, ERROR};
use crate::app::reesabers::{BrowseQuery, ReeAction, ReeView, Scope};
use crate::platform::FileDialog;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, text_width};
use crate::ui::Action;

/// A "not drawn" badge at `at` (its left centre), with its tooltip.
fn badge(ui: &egui::Ui, at: egui::Pos2, tip: &str, id: &str) {
    let bf = font(10.5, Weight::Semibold);
    let bw = text_width(ui, "not drawn", &bf) + 12.0;
    let br = Rect::from_min_size(pos2(at.x, at.y - 8.0), vec2(bw, 16.0));
    ui.painter().rect_filled(br, 8.0, rgba(255, 255, 255, 0.08));
    ui.painter().text(
        br.center(),
        Align2::CENTER_CENTER,
        "not drawn",
        bf,
        style::DIM,
    );
    let _ = ui
        .interact(br, Id::unique(("ree-badge", id)), Sense::hover())
        .on_hover_text(tip);
}

/// A list head's accent button (icon and label) in `r`; clicked.
#[allow(clippy::too_many_arguments)]
fn head_button(
    ui: &egui::Ui,
    icons: &mut Icons,
    r: Rect,
    icon: Icon,
    label: &str,
    tip: &str,
    id: &str,
    enabled: bool,
) -> bool {
    let resp = ui
        .interact(r, Id::unique(("ree-head", id)), Sense::CLICK)
        .on_hover_text(tip);
    let c = if !enabled {
        style::FAINT
    } else if resp.hovered() {
        style::ACCENT_HOVER
    } else {
        style::ACCENT
    };
    icons.paint(
        ui,
        icon,
        Rect::from_min_size(pos2(r.left(), r.center().y - 6.0), vec2(12.0, 12.0)),
        c,
    );
    ui.painter().text(
        pos2(r.left() + 16.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        font(12.0, Weight::Semibold),
        c,
    );
    widgets::probe(ui, || format!("ree:{id}"), r, Some(enabled));
    enabled && resp.clicked()
}

/// The page's effect title: what the effect is, then what its mode does.
fn effect_title(effect: &rs::Effect, mode: u8) -> String {
    match rs::EFFECT_MODES.get(mode as usize).map(|(_, said)| *said) {
        Some(said) if !said.is_empty() => format!("{}. {said}", effect.description),
        _ => format!("{}.", effect.description),
    }
}

impl ReeUi {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn setup(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        scope: Scope,
        actions: &mut Vec<Action>,
    ) {
        if let Some((text, show)) = &v.mine_note {
            *y += hint(ui, pos2(x, *y), w, text, style::FAINT) + 2.0;
            if *show {
                if link(ui, pos2(x, *y), "Show mine", "showMine").1 {
                    actions.push(Action::Ree(ReeAction::Source(Source::Mine)));
                }
                *y += 20.0;
            }
        }
        for cat in scope.categories() {
            *y += 6.0;
            let f = font(13.0, Weight::Semibold);
            ui.painter().text(
                pos2(x, *y),
                Align2::LEFT_TOP,
                cat.name,
                f.clone(),
                if cat.drawn { style::TEXT } else { style::DIM },
            );
            let nw = text_width(ui, cat.name, &f);
            let head = Rect::from_min_size(pos2(x, *y), vec2(nw, 18.0));
            if !cat.drawn {
                let tip = format!(
                    "Kept in the setup and saved with it. {}",
                    cat.note.unwrap_or("")
                );
                badge(ui, pos2(x + nw + 8.0, *y + 9.0), &tip, cat.id);
            } else if let Some(n) = cat.note {
                let _ = ui
                    .interact(head, Id::unique(("ree-cat", cat.id)), Sense::hover())
                    .on_hover_text(n);
            }
            *y += 24.0;
            for key in cat.lists {
                self.list(ui, icons, open, y, x, w, v, scope, key, actions);
            }
            self.effects(ui, open, y, x, w, v, cat.id, actions);
        }
        self.local(ui, icons, y, x, w, v, actions);
        *y += 6.0;
        let (r, copy) = button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::Link),
            "Copy link",
            "copyLink",
            v.local_notice.is_none(),
        );
        let _ = ui
            .interact(
                r,
                Id::unique(("ree-copy-link-tip", scope.index())),
                Sense::hover(),
            )
            .on_hover_text(
                v.local_notice
                    .as_deref()
                    .unwrap_or("Copy a link that shows your setup to anyone opening it."),
            );
        if copy {
            actions.push(Action::Ree(ReeAction::CopyLink));
        }
        let (clear, cleared) = button(
            ui,
            icons,
            r.right() + 6.0,
            *y,
            Some(Icon::TrashCan),
            "Clear",
            "clear",
            scope.lists().any(|k| !v.mine.list(k).is_empty()),
        );
        let _ = ui
            .interact(
                clear,
                Id::unique(("ree-clear-tip", scope.index())),
                Sense::hover(),
            )
            .on_hover_text("Empty the lists above.");
        if cleared {
            self.open_group = None;
            let mut next = v.mine.clone();
            for i in scope.lists().filter_map(rs::list_index) {
                next.lists[i].clear();
            }
            actions.push(Action::Ree(ReeAction::Mine(next)));
        }
        *y += 38.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn list(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        scope: Scope,
        key: &'static str,
        actions: &mut Vec<Action>,
    ) {
        let list = rs::list_of(key).unwrap();
        let groups = v.mine.list(key);
        let full = groups.len() >= rs::MAX_GROUPS;
        ui.painter().text(
            pos2(x + 8.0, *y + 9.0),
            Align2::LEFT_CENTER,
            list.name,
            font(12.5, Weight::Regular),
            style::DIM,
        );
        let f = font(12.0, Weight::Semibold);
        let aw = text_width(ui, "Add", &f) + 26.0;
        let ar = Rect::from_min_size(pos2(x + w - aw, *y), vec2(aw, 18.0));
        let copy = rs::copy_hand(&v.mine, key);
        if let Some(copy) = &copy {
            let cw = text_width(ui, &copy.label, &f) + 26.0;
            let cr = Rect::from_min_size(pos2(ar.left() - 8.0 - cw, *y), vec2(cw, 18.0));
            let id = format!("copyHand:{key}");
            if head_button(
                ui,
                icons,
                cr,
                Icon::Copy,
                &copy.label,
                &copy.title,
                &id,
                copy.enabled,
            ) {
                match copy.question {
                    Some(_) => self.confirm_copy = Some(key),
                    None => self.copy_other_hand(v, key, actions),
                }
            }
        }
        let tip = if full {
            format!("At most {} groups", rs::MAX_GROUPS)
        } else {
            "Add a preset from the portal".to_owned()
        };
        if head_button(
            ui,
            icons,
            ar,
            Icon::Plus,
            "Add",
            &tip,
            &format!("add:{key}"),
            !full,
        ) {
            let cat = rs::category_of(list.category).unwrap();
            let s = &mut self.scopes[scope.index()];
            s.browsing = true;
            s.add_target_list = Some(key);
            actions.push(Action::Ree(ReeAction::Browse(
                scope,
                BrowseQuery {
                    parts: cat.part,
                    page: 1,
                    ..v.scope(scope).browse.clone()
                },
            )));
        }
        *y += 22.0;
        let question = copy
            .and_then(|c| c.question)
            .filter(|_| self.confirm_copy == Some(key));
        if let Some(question) = question {
            *y += hint(ui, pos2(x + 8.0, *y), w - 8.0, &question, style::TEXT) + 4.0;
            let (rw, replace) = link(
                ui,
                pos2(x + 8.0, *y),
                "Replace",
                &format!("copyHandYes:{key}"),
            );
            let at = pos2(x + 8.0 + rw + 14.0, *y);
            if link(ui, at, "Cancel", &format!("copyHandNo:{key}")).1 {
                self.confirm_copy = None;
            }
            if replace {
                self.copy_other_hand(v, key, actions);
            }
            *y += 22.0;
        }
        if groups.is_empty() {
            ui.painter().text(
                pos2(x + 8.0, *y + 8.0),
                Align2::LEFT_CENTER,
                "Empty",
                font(11.5, Weight::Regular),
                style::FAINT,
            );
            *y += 20.0;
        }
        for i in 0..groups.len() {
            self.group(ui, icons, open, y, x, w, v, key, i, actions);
        }
        *y += 4.0;
    }

    fn copy_other_hand(&mut self, v: &ReeView, key: &'static str, actions: &mut Vec<Action>) {
        self.confirm_copy = None;
        if let Some(next) = rs::copy_other_hand(&v.mine, key) {
            self.open_group = None;
            actions.push(Action::Ree(ReeAction::Mine(next)));
        }
    }

    /// A category's base game effects (the mod's preferences): their modes, a Custom one's visibility.
    #[allow(clippy::too_many_arguments)]
    fn effects(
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
            Align2::LEFT_CENTER,
            "Base game effects",
            font(12.5, Weight::Regular),
            style::DIM,
        );
        *y += 22.0;
        let preferences = v.mine.preferences.clone().unwrap_or_default();
        let modes: Vec<String> = rs::EFFECT_MODES
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect();
        for (i, effect) in rs::EFFECTS.iter().enumerate() {
            if effect.category != category {
                continue;
            }
            let setting = &preferences.effects[i];
            let write = |f: &dyn Fn(&mut EffectSetting)| {
                let mut next = v.mine.clone();
                f(&mut next
                    .preferences
                    .get_or_insert_with(Preferences::default)
                    .effects[i]);
                Action::Ree(ReeAction::Mine(next))
            };
            let row_y = *y;
            let id = format!("effect:{}", effect.key);
            if let Some(k) = select_row(
                ui,
                open,
                y,
                x + 8.0,
                w - 8.0,
                effect.name,
                &effect_title(effect, setting.mode),
                &id,
                &modes,
                setting.mode as usize,
            ) {
                actions.push(write(&|s| s.mode = k as u8));
            }
            if !effect.drawn {
                let nw = text_width(ui, effect.name, &font(13.0, Weight::Regular));
                let at = pos2(x + 8.0 + 10.0 + nw + 8.0, row_y + 16.0);
                badge(ui, at, rs::EFFECTS_NOT_DRAWN, effect.key);
            }
            if setting.mode == EffectSetting::CUSTOM {
                visibility_rows(
                    ui,
                    open,
                    y,
                    x + 16.0,
                    w - 16.0,
                    &setting.visibility,
                    "Simple: where the effect shows; Advanced: the one Unity layer it is drawn on.",
                    &|k| format!("{id}:{k}"),
                    &|edit| write(&|s| edit(&mut s.visibility)),
                    actions,
                );
            }
        }
        *y += 4.0;
    }

    /// The local presets' controls: a file, a URL, what the last load said.
    #[allow(clippy::too_many_arguments)]
    fn local(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        actions: &mut Vec<Action>,
    ) {
        *y += 6.0;
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            "Local presets",
            font(13.0, Weight::Semibold),
            style::TEXT,
        );
        *y += 24.0;
        *y += hint(ui, pos2(x, *y), w, rs::LOCAL_HINT, style::FAINT) + 6.0;
        let (r, pick) = button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::FolderOpen),
            "Load from a file",
            "localFile",
            !v.local_loading,
        );
        let _ = ui
            .interact(r, Id::unique("ree-local-file-tip"), Sense::hover())
            .on_hover_text("Load a .reesaber or .json preset from this device.");
        if pick {
            actions.push(Action::FileDialog(FileDialog::ReesaberPreset));
        }
        *y += 38.0;
        if v.local_added != self.local_added_seen {
            self.local_added_seen = v.local_added;
            self.local_url.clear();
        }
        let label = "Load from a URL";
        let bw = 28.0 + text_width(ui, label, &font(13.0, Weight::Regular)) + 21.0;
        let tr = Rect::from_min_size(pos2(x, *y + 1.0), vec2((w - bw - 8.0).max(80.0), 28.0));
        let te = egui::TextEdit::singleline(&mut self.local_url)
            .id(Id::unique("ree-local-url"))
            .font(font(13.0, Weight::Regular))
            .hint_text("https://.../preset.reesaber")
            .margin(vec2(6.0, 4.0));
        let resp = ui.put(tr, te);
        widgets::probe(ui, || "ree:localUrlText".into(), tr, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !v.local_loading && !self.local_url.trim().is_empty();
        let (br, load) = button(
            ui,
            icons,
            tr.right() + 8.0,
            *y,
            Some(Icon::Globe),
            label,
            "localUrl",
            ready,
        );
        let _ = ui
            .interact(br, Id::unique("ree-local-url-tip"), Sense::hover())
            .on_hover_text("Load a .reesaber or .json preset from a link.");
        if ready && (load || enter) {
            actions.push(Action::Ree(ReeAction::LoadLocalUrl(self.local_url.clone())));
        }
        *y += 38.0;
        let said = if v.local_loading {
            Some(("Loading...", style::DIM))
        } else {
            v.local_message
                .as_ref()
                .map(|(text, error)| (text.as_str(), if *error { ERROR } else { style::DIM }))
        };
        if let Some((text, color)) = said {
            let h = hint(ui, pos2(x, *y), w, text, color);
            widgets::probe(
                ui,
                || {
                    format!(
                        "ree:localMessage:{}",
                        text.chars().take(80).collect::<String>()
                    )
                },
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                Some(color == ERROR),
            );
            *y += h + 6.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn group(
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
        let g = &v.mine.list(key)[i];
        let p = v.record(g.preset_id);
        let file = p.and_then(|p| p.files.iter().find(|f| f.id == g.file_id));
        let is_open = self.open_group == Some((key, i));
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 40.0));
        ui.painter().rect_filled(
            r,
            8.0,
            if is_open {
                rgba(255, 255, 255, 0.07)
            } else {
                rgba(255, 255, 255, 0.03)
            },
        );
        let local = rs::is_local(g.preset_id);
        let placeholder = match p.and_then(|p| p.local.as_ref()) {
            Some((_, true)) => Icon::Globe,
            _ if local => Icon::FolderOpen,
            _ => Icon::WandSparkles,
        };
        self.paint_cover(
            ui,
            icons,
            Rect::from_min_size(pos2(r.left() + 5.0, r.top() + 5.0), vec2(30.0, 30.0)),
            egui::CornerRadius::same(7),
            (placeholder, 14.0),
            p.and_then(|p| p.cover.as_ref()),
        );
        let name = match p {
            Some(p) => p.name.clone(),
            None if local => "Local preset".to_owned(),
            None => format!("Preset {}", js_number(g.preset_id)),
        };
        let sub = if local && p.is_none() {
            "Not on this device any more".to_owned()
        } else if v.missing.contains(&g.preset_id) {
            "Not on the portal any more".to_owned()
        } else {
            let mut parts = vec![file.map_or_else(
                || format!("file {}", js_number(g.file_id)),
                |f| f.name.clone(),
            )];
            if let Some((origin, _)) = p.and_then(|p| p.local.as_ref()) {
                parts.push(origin.clone());
            } else if let Some(a) = p.map(|p| p.author.clone()).filter(|a| !a.is_empty()) {
                parts.push(format!("by {a}"));
            }
            parts.join(" · ")
        };
        let tw = w - 45.0 - 3.0 * 32.0;
        let nf = font(13.0, Weight::Regular);
        let sf = font(11.0, Weight::Regular);
        ui.painter().text(
            pos2(r.left() + 42.0, r.top() + 13.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &name, &nf, tw),
            nf,
            style::TEXT,
        );
        ui.painter().text(
            pos2(r.left() + 42.0, r.top() + 29.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &sub, &sf, tw),
            sf,
            style::FAINT,
        );
        widgets::probe(ui, || format!("ree:group:{key}:{i}"), r, Some(is_open));
        let b = |k: usize| {
            Rect::from_min_size(
                pos2(r.right() - 32.0 * (3 - k) as f32, r.top() + 6.0),
                vec2(28.0, 28.0),
            )
        };
        let edit = |f: &dyn Fn(&mut Vec<Group>)| {
            let mut next = v.mine.clone();
            if let Some(l) = rs::list_index(key) {
                f(&mut next.lists[l]);
            }
            ReeAction::Mine(next)
        };
        if icon_button(
            ui,
            icons,
            b(0),
            Icon::ArrowUp,
            "Move up (groups draw in this order)",
            &format!("up:{key}:{i}"),
            i > 0,
        ) {
            self.open_group = None;
            actions.push(Action::Ree(edit(&|l| {
                let g = l.remove(i);
                l.insert(i - 1, g);
            })));
        }
        if icon_button(
            ui,
            icons,
            b(1),
            Icon::Gear,
            if is_open { "Hide settings" } else { "Settings" },
            &format!("settings:{key}:{i}"),
            true,
        ) {
            self.open_group = if is_open { None } else { Some((key, i)) };
        }
        if icon_button(
            ui,
            icons,
            b(2),
            Icon::Xmark,
            "Remove",
            &format!("remove:{key}:{i}"),
            true,
        ) {
            self.open_group = None;
            actions.push(Action::Ree(edit(&|l| {
                l.remove(i);
            })));
        }
        *y += 44.0;
        if is_open {
            self.settings(ui, icons, open, y, x + 8.0, w - 8.0, v, key, i, actions);
        }
    }
}
