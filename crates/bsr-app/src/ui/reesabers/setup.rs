use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, Group, Source};
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::controls::{badge, button, head_button, icon_button, link};
use super::ReeUi;
use crate::app::reesabers::{BrowseQuery, LocalOrigin, ReeAction, ReeView, Scope};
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
        for category in scope.categories() {
            *y += 6.0;
            let name_font = font(13.0, Weight::Semibold);
            ui.painter().text(
                pos2(x, *y),
                Align2::LEFT_TOP,
                category.name,
                name_font.clone(),
                if category.drawn {
                    style::TEXT
                } else {
                    style::DIM
                },
            );
            let name_width = text_width(ui, category.name, &name_font);
            let head = Rect::from_min_size(pos2(x, *y), vec2(name_width, 18.0));
            if !category.drawn {
                let tip = format!(
                    "Kept in the setup and saved with it. {}",
                    category.note.unwrap_or("")
                );
                badge(ui, pos2(x + name_width + 8.0, *y + 9.0), &tip, category.id);
            } else if let Some(note) = category.note {
                let _ = ui
                    .interact(head, Id::unique(("ree-cat", category.id)), Sense::hover())
                    .on_hover_text(note);
            }
            *y += 24.0;
            for key in category.lists {
                self.list(ui, icons, open, y, x, w, v, scope, key, actions);
            }
            self.effects(ui, open, y, x, w, v, category.id, actions);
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
            scope.lists().any(|key| !v.mine.list(key).is_empty()),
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
        let button_font = font(12.0, Weight::Semibold);
        let add_width = text_width(ui, "Add", &button_font) + 26.0;
        let add_rect = Rect::from_min_size(pos2(x + w - add_width, *y), vec2(add_width, 18.0));
        let copy = rs::copy_hand(&v.mine, key);
        if let Some(copy) = &copy {
            let copy_width = text_width(ui, &copy.label, &button_font) + 26.0;
            let copy_rect = Rect::from_min_size(
                pos2(add_rect.left() - 8.0 - copy_width, *y),
                vec2(copy_width, 18.0),
            );
            let id = format!("copyHand:{key}");
            if head_button(
                ui,
                icons,
                copy_rect,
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
            add_rect,
            Icon::Plus,
            "Add",
            &tip,
            &format!("add:{key}"),
            !full,
        ) {
            let category = rs::category_of(list.category).unwrap();
            let scope_ui = &mut self.scopes[scope.index()];
            scope_ui.browsing = true;
            scope_ui.add_target_list = Some(key);
            actions.push(Action::Ree(ReeAction::Browse(
                scope,
                BrowseQuery {
                    parts: category.part,
                    page: 1,
                    ..v.scope(scope).browse.clone()
                },
            )));
        }
        *y += 22.0;
        let question = copy
            .and_then(|copy| copy.question)
            .filter(|_| self.confirm_copy == Some(key));
        if let Some(question) = question {
            *y += hint(ui, pos2(x + 8.0, *y), w - 8.0, &question, style::TEXT) + 4.0;
            let (replace_width, replace) = link(
                ui,
                pos2(x + 8.0, *y),
                "Replace",
                &format!("copyHandYes:{key}"),
            );
            let at = pos2(x + 8.0 + replace_width + 14.0, *y);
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
        let group = &v.mine.list(key)[i];
        let record = v.record(group.preset_id);
        let file = record.and_then(|record| record.files.iter().find(|f| f.id == group.file_id));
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
        let local = rs::is_local(group.preset_id);
        let origin = record.and_then(|record| record.local.as_ref());
        let placeholder = match origin {
            Some(LocalOrigin { from_url: true, .. }) => Icon::Globe,
            _ if local => Icon::FolderOpen,
            _ => Icon::SaberPresets,
        };
        self.paint_cover(
            ui,
            icons,
            Rect::from_min_size(pos2(r.left() + 5.0, r.top() + 5.0), vec2(30.0, 30.0)),
            egui::CornerRadius::same(7),
            (placeholder, 14.0),
            record.and_then(|record| record.cover.as_ref()),
        );
        let name = match record {
            Some(record) => record.name.clone(),
            None if local => "Local preset".to_owned(),
            None => format!("Preset {}", js_number(group.preset_id)),
        };
        let sub = if local && record.is_none() {
            "Not on this device any more".to_owned()
        } else if v.missing.contains(&group.preset_id) {
            "Not on the portal any more".to_owned()
        } else {
            let mut parts = vec![file.map_or_else(
                || format!("file {}", js_number(group.file_id)),
                |f| f.name.clone(),
            )];
            if let Some(origin) = origin {
                parts.push(origin.text.clone());
            } else if let Some(author) = record
                .map(|record| record.author.clone())
                .filter(|author| !author.is_empty())
            {
                parts.push(format!("by {author}"));
            }
            parts.join(" · ")
        };
        let text_room = w - 45.0 - 3.0 * 32.0;
        let name_font = font(13.0, Weight::Regular);
        let sub_font = font(11.0, Weight::Regular);
        ui.painter().text(
            pos2(r.left() + 42.0, r.top() + 13.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &name, &name_font, text_room),
            name_font,
            style::TEXT,
        );
        ui.painter().text(
            pos2(r.left() + 42.0, r.top() + 29.0),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &sub, &sub_font, text_room),
            sub_font,
            style::FAINT,
        );
        widgets::probe(ui, || format!("ree:group:{key}:{i}"), r, Some(is_open));
        let button_rect = |k: usize| {
            Rect::from_min_size(
                pos2(r.right() - 32.0 * (3 - k) as f32, r.top() + 6.0),
                vec2(28.0, 28.0),
            )
        };
        let edit = |change: &dyn Fn(&mut Vec<Group>)| {
            let mut next = v.mine.clone();
            if let Some(list) = rs::list_index(key) {
                change(&mut next.lists[list]);
            }
            ReeAction::Mine(next)
        };
        if icon_button(
            ui,
            icons,
            button_rect(0),
            Icon::ArrowUp,
            "Move up (groups draw in this order)",
            &format!("up:{key}:{i}"),
            i > 0,
        ) {
            self.open_group = None;
            actions.push(Action::Ree(edit(&|groups| {
                let group = groups.remove(i);
                groups.insert(i - 1, group);
            })));
        }
        if icon_button(
            ui,
            icons,
            button_rect(1),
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
            button_rect(2),
            Icon::Xmark,
            "Remove",
            &format!("remove:{key}:{i}"),
            true,
        ) {
            self.open_group = None;
            actions.push(Action::Ree(edit(&|groups| {
                groups.remove(i);
            })));
        }
        *y += 44.0;
        if is_open {
            self.settings(ui, icons, open, y, x + 8.0, w - 8.0, v, key, i, actions);
        }
    }
}
