use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, Group, Source};
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::controls::{button, icon_button, link};
use super::ReeUi;
use crate::app::reesabers::{BrowseQuery, ReeAction, ReeView, Scope};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, text_width};
use crate::ui::Action;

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
                let bf = font(10.5, Weight::Semibold);
                let bw = text_width(ui, "not drawn", &bf) + 12.0;
                let br = Rect::from_min_size(pos2(x + nw + 8.0, *y + 1.0), vec2(bw, 16.0));
                ui.painter().rect_filled(br, 8.0, rgba(255, 255, 255, 0.08));
                ui.painter().text(
                    br.center(),
                    Align2::CENTER_CENTER,
                    "not drawn",
                    bf,
                    style::DIM,
                );
                let _ = ui
                    .interact(br, Id::unique(("ree-badge", cat.id)), Sense::hover())
                    .on_hover_text(format!(
                        "Kept in the setup and saved with it. {}",
                        cat.note.unwrap_or("")
                    ));
            } else if let Some(n) = cat.note {
                let _ = ui
                    .interact(head, Id::unique(("ree-cat", cat.id)), Sense::hover())
                    .on_hover_text(n);
            }
            *y += 24.0;
            for key in cat.lists {
                self.list(ui, icons, open, y, x, w, v, scope, key, actions);
            }
        }
        *y += 6.0;
        let (r, copy) = button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::Link),
            "Copy link",
            "copyLink",
            true,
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
        let resp = ui
            .interact(ar, Id::unique(("ree-add", key)), Sense::CLICK)
            .on_hover_text(if full {
                format!("At most {} groups", rs::MAX_GROUPS)
            } else {
                "Add a preset from the portal".to_owned()
            });
        let c = if full {
            style::FAINT
        } else if resp.hovered() {
            style::ACCENT_HOVER
        } else {
            style::ACCENT
        };
        icons.paint(
            ui,
            Icon::Plus,
            Rect::from_min_size(pos2(ar.left(), ar.center().y - 6.0), vec2(12.0, 12.0)),
            c,
        );
        ui.painter().text(
            pos2(ar.left() + 16.0, ar.center().y),
            Align2::LEFT_CENTER,
            "Add",
            f,
            c,
        );
        widgets::probe(ui, || format!("ree:add:{key}"), ar, Some(!full));
        if !full && resp.clicked() {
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
        self.paint_cover(
            ui,
            icons,
            Rect::from_min_size(pos2(r.left() + 5.0, r.top() + 5.0), vec2(30.0, 30.0)),
            egui::CornerRadius::same(7),
            14.0,
            p.and_then(|p| p.cover.as_ref()),
        );
        let name = p.map_or_else(
            || format!("Preset {}", js_number(g.preset_id)),
            |p| p.name.clone(),
        );
        let sub = if v.missing.contains(&g.preset_id) {
            "Not on the portal any more".to_owned()
        } else {
            let mut parts = vec![file.map_or_else(
                || format!("file {}", js_number(g.file_id)),
                |f| f.name.clone(),
            )];
            if let Some(a) = p.map(|p| p.author.clone()).filter(|a| !a.is_empty()) {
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
