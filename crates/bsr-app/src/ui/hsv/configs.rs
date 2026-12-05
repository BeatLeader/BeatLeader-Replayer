use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use bsr_shell_hud::hsv;
use bsr_shell_hud::hsvedit as e;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::controls::{button, field};
use super::{entry, ConfigEntry, HsvUi, ImportSource, Work, DEFAULT_NEW_NAME, NAME_MAX_CHARS};
use crate::app::hsv::StatsView;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, section, text_width};
use crate::ui::{Action, View};

const LOCAL_ACTIONS_W: f32 = 72.0;
const MESSAGE_ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);

#[derive(Clone, Copy)]
enum ConfigButton {
    New,
    File,
    Paste,
    Url,
    Export,
}

impl ConfigButton {
    const ALL: [ConfigButton; 5] = [Self::New, Self::File, Self::Paste, Self::Url, Self::Export];

    fn id(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::File => "file",
            Self::Paste => "paste",
            Self::Url => "url",
            Self::Export => "export",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::New => Icon::Plus,
            Self::File => Icon::FileImport,
            Self::Paste => Icon::Copy,
            Self::Url => Icon::Link,
            Self::Export => Icon::FileExport,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::File => "File",
            Self::Paste => "Paste",
            Self::Url => "URL",
            Self::Export => "Export",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Self::New => "A new config: name it and pick what it starts from",
            Self::File => "Import a HitScoreVisualizer config file (.json, .hsv, .hsvconfig)",
            Self::Paste => "Paste a config's JSON",
            Self::Url => "A config's URL, or a BeatLeader config id / link",
            Self::Export => "Save the selected config as HitScoreVisualizer JSON",
        }
    }
}

#[derive(Clone, Copy)]
enum LocalConfigAction {
    Edit,
    Delete,
}

impl LocalConfigAction {
    const ALL: [LocalConfigAction; 2] = [Self::Edit, Self::Delete];

    fn id(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Delete => "delete",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Edit => Icon::Pen,
            Self::Delete => Icon::TrashCan,
        }
    }

    fn tip(self, name: &str) -> String {
        match self {
            Self::Edit => format!("Edit \"{name}\""),
            Self::Delete => format!("Delete \"{name}\" (Undo follows)"),
        }
    }

    fn action(self, id: String) -> Action {
        match self {
            Self::Edit => Action::HsvSelect(id),
            Self::Delete => Action::HsvDelete(id),
        }
    }
}

pub(super) struct ConfigRow<'a> {
    pub(super) id: &'a str,
    pub(super) name: &'a str,
    pub(super) tag: &'a str,
    pub(super) note: &'a str,
}

pub(super) fn config_row(
    ui: &egui::Ui,
    y: &mut f32,
    x: f32,
    w: f32,
    selected: &str,
    row: ConfigRow,
    actions_w: f32,
) -> bool {
    let ConfigRow {
        id,
        name,
        tag,
        note,
    } = row;
    let r = Rect::from_min_size(pos2(x, *y), vec2(w - actions_w, 30.0));
    let resp = ui.interact(r, Id::unique(("hsv-item", id)), Sense::CLICK);
    let on = id == selected;
    ui.painter().rect_filled(
        r,
        8.0,
        if on {
            style::ACCENT_SOFT
        } else if resp.hovered() {
            rgba(255, 255, 255, 0.07)
        } else {
            rgba(255, 255, 255, 0.03)
        },
    );
    if on {
        ui.painter().rect_stroke(
            r,
            8.0,
            Stroke::new(1.0, rgba(232, 49, 125, 0.55)),
            StrokeKind::Inside,
        );
    }
    let f = font(13.0, Weight::Regular);
    let tf = font(10.5, Weight::Semibold);
    let tw = text_width(ui, tag, &tf);
    ui.painter().text(
        pos2(r.left() + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        widgets::ellipsize(ui, name, &f, r.width() - tw - 36.0),
        f,
        style::TEXT,
    );
    if !tag.is_empty() {
        let tr = Rect::from_min_size(
            pos2(r.right() - 10.0 - tw - 12.0, r.center().y - 9.0),
            vec2(tw + 12.0, 18.0),
        );
        ui.painter().rect_filled(tr, 9.0, rgba(255, 255, 255, 0.08));
        ui.painter()
            .text(tr.center(), Align2::CENTER_CENTER, tag, tf, style::DIM);
    }
    widgets::probe(ui, || format!("hsv:item:{id}"), r, Some(on));
    *y += 34.0;
    let resp = if note.is_empty() {
        resp
    } else {
        resp.on_hover_text(note)
    };
    resp.clicked()
}

fn builtin_rows(
    ui: &egui::Ui,
    y: &mut f32,
    x: f32,
    w: f32,
    selected: &str,
    actions: &mut Vec<Action>,
) {
    for b in e::BUILTINS {
        let row = ConfigRow {
            id: b.id(),
            name: b.name,
            tag: "built-in",
            note: b.note,
        };
        if config_row(ui, y, x, w, selected, row, 0.0) {
            actions.push(Action::HsvSelect(b.id().into()));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn local_rows(
    ui: &egui::Ui,
    icons: &mut Icons,
    y: &mut f32,
    x: f32,
    w: f32,
    selected: &str,
    s: &Settings,
    actions: &mut Vec<Action>,
) {
    let locals: Vec<Json> = s
        .get("hitScoreConfigs")
        .and_then(Json::as_array)
        .map(<[Json]>::to_vec)
        .unwrap_or_default();
    for l in &locals {
        let lid = l.get("id").map(Json::to_js_string).unwrap_or_default();
        let id = format!("local:{lid}");
        let name = l.get("name").map(Json::to_js_string).unwrap_or_default();
        let r = l
            .get("config")
            .map_or_else(|| hsv::load_config(&Json::Null), hsv::load_config);
        let tag = if r.usable {
            "yours"
        } else if r.state == hsv::ConfigState::ValidationFailed {
            "invalid"
        } else {
            r.state.as_str()
        };
        let ry = *y;
        let note = hsv::state_description(r.state, r.config.as_ref());
        let row = ConfigRow {
            id: &id,
            name: &name,
            tag,
            note: &note,
        };
        if config_row(ui, y, x, w, selected, row, LOCAL_ACTIONS_W) {
            actions.push(Action::HsvSelect(id.clone()));
        }
        for (k, act) in LocalConfigAction::ALL.into_iter().enumerate() {
            let br =
                Rect::from_min_size(pos2(x + w - 68.0 + k as f32 * 36.0, ry), vec2(30.0, 30.0));
            let resp = ui
                .interact(
                    br,
                    Id::unique(("hsv-item-action", act.id(), &id)),
                    Sense::CLICK,
                )
                .on_hover_text(act.tip(&name));
            ui.painter().rect_filled(
                br,
                8.0,
                if resp.hovered() {
                    rgba(255, 255, 255, 0.12)
                } else {
                    rgba(255, 255, 255, 0.05)
                },
            );
            icons.paint(
                ui,
                act.icon(),
                Rect::from_center_size(br.center(), vec2(14.0, 14.0)),
                style::TEXT,
            );
            widgets::probe(ui, || format!("hsv:{}:{id}", act.id()), br, None);
            if resp.clicked() {
                actions.push(act.action(id.clone()));
            }
        }
    }
}

fn shared_import(
    ui: &egui::Ui,
    icons: &mut Icons,
    y: &mut f32,
    x: f32,
    name: &str,
    actions: &mut Vec<Action>,
) {
    let t = format!("Shared on this page: \"{name}\" ");
    ui.painter().text(
        pos2(x, *y + 15.0),
        Align2::LEFT_CENTER,
        &t,
        font(12.0, Weight::Regular),
        style::DIM,
    );
    let tw = text_width(ui, &t, &font(12.0, Weight::Regular));
    if button(
        ui,
        icons,
        x + tw + 4.0,
        *y,
        None,
        "Import",
        "importShared",
        true,
    )
    .1
    {
        actions.push(Action::HsvImportShared);
    }
    *y += 36.0;
}

#[allow(clippy::too_many_arguments)]
fn message(
    ui: &egui::Ui,
    y: &mut f32,
    x: f32,
    w: f32,
    text: &str,
    error: bool,
    undo: bool,
    actions: &mut Vec<Action>,
) {
    let c = if error { MESSAGE_ERROR } else { style::DIM };
    let h = hint(ui, pos2(x, *y), w - if undo { 60.0 } else { 0.0 }, text, c);
    widgets::probe(
        ui,
        || "hsv:message".into(),
        Rect::from_min_size(pos2(x, *y), vec2(w, h)),
        Some(error),
    );
    if undo {
        let ur = Rect::from_min_size(pos2(x + w - 50.0, *y - 2.0), vec2(50.0, 18.0));
        let resp = ui.interact(ur, Id::unique("hsv-undo"), Sense::CLICK);
        ui.painter().text(
            ur.left_center(),
            Align2::LEFT_CENTER,
            "Undo",
            font(12.0, Weight::Semibold),
            if resp.hovered() {
                style::ACCENT_HOVER
            } else {
                style::ACCENT
            },
        );
        widgets::probe(ui, || "hsv:undo".into(), ur, None);
        if resp.clicked() {
            actions.push(Action::HsvUndo);
        }
    }
    *y += h + 8.0;
}

impl HsvUi {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::ui) fn tab(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        left: f32,
        width: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let x = left + 10.0;
        let w = width - 20.0;
        *y += hint(ui, pos2(x, *y), w, &view.hsv.active, style::FAINT) + 8.0;
        *y += 10.0;
        section(ui, pos2(x, *y), "Configs");
        *y += 22.0;
        let sel = Self::selected(s);
        builtin_rows(ui, y, x, w, &sel, actions);
        local_rows(ui, icons, y, x, w, &sel, s, actions);
        let server = view.hsv.server.clone();
        self.server_rows(ui, icons, y, x, w, &sel, &server, actions);
        if let Some(name) = &view.hsv.shared {
            shared_import(ui, icons, y, x, name, actions);
        }
        *y += 4.0;
        self.config_buttons(ui, icons, y, x, w, actions);
        *y += 38.0;
        if let Some(source) = self.import_source {
            self.import_box(ui, icons, y, x, w, source, view, actions);
        }
        self.close_finished_import(view);
        if let Some((text, error, undo)) = &view.hsv.message {
            message(ui, y, x, w, text, *error, *undo, actions);
        }
        *y += 10.0;
        section(ui, pos2(x, *y), "BeatLeader");
        *y += 22.0;
        let current = entry(s, &server, &sel).or_else(|| entry(s, &server, "master"));
        let selected_name = current.as_ref().map_or("", |c| c.name.as_str());
        self.server_box(ui, icons, y, x, w, &server, (&sel, selected_name), actions);
        *y += 10.0;
        section(ui, pos2(x, *y), "Editor");
        *y += 22.0;
        if self.creating {
            self.start_dialog(ui, icons, y, x, w, current.as_ref(), actions);
        }
        let Some(current) = current else {
            return;
        };
        self.editor(ui, icons, y, x, w, current, view, s, actions);
    }

    fn config_buttons(
        &mut self,
        ui: &egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        actions: &mut Vec<Action>,
    ) {
        let mut bx = x;
        for b in ConfigButton::ALL {
            let label = b.label();
            let f = font(13.0, Weight::Regular);
            if bx + 49.0 + text_width(ui, label, &f) > x + w {
                bx = x;
                *y += 36.0;
            }
            let (r, clicked) = button(ui, icons, bx, *y, Some(b.icon()), label, b.id(), true);
            let _ = ui
                .interact(r, Id::unique(("hsv-btn-tip", b.id())), Sense::hover())
                .on_hover_text(b.tip());
            if clicked {
                self.press_config_button(b, actions);
            }
            bx = r.right() + 6.0;
        }
    }

    fn press_config_button(&mut self, b: ConfigButton, actions: &mut Vec<Action>) {
        match b {
            ConfigButton::New => {
                self.creating = true;
                self.new_name = DEFAULT_NEW_NAME.into();
                self.new_pick = String::new();
            }
            ConfigButton::File => {
                actions.push(Action::FileDialog(crate::platform::FileDialog::ImportHsv))
            }
            ConfigButton::Paste => self.import_source = Some(ImportSource::Paste),
            ConfigButton::Url => self.import_source = Some(ImportSource::Url),
            ConfigButton::Export => actions.push(Action::HsvExport),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn import_box(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        source: ImportSource,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let paste = source == ImportSource::Paste;
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, if paste { 120.0 } else { 30.0 }));
        let id = Id::unique(("hsv-import", paste));
        match source {
            ImportSource::Paste => {
                let te = egui::TextEdit::multiline(&mut self.import_text)
                    .id(id)
                    .font(egui::FontId::monospace(12.0))
                    .hint_text("{ \"majorVersion\": 3, ... }")
                    .desired_rows(6);
                ui.put(r, te);
            }
            ImportSource::Url => {
                let te = egui::TextEdit::singleline(&mut self.import_link)
                    .id(id)
                    .font(font(13.0, Weight::Regular))
                    .hint_text("https://... or a BeatLeader config id / ?hsvConfig= link");
                ui.put(r, te);
            }
        }
        widgets::probe(ui, || "hsv:importField".into(), r, None);
        *y = r.bottom() + 6.0;
        let (gr, go) = button(ui, icons, x, *y, None, "Import", "importGo", true);
        if go {
            self.import_pending_serial = Some(view.hsv.serial);
            actions.push(match source {
                ImportSource::Paste => Action::HsvImportText {
                    text: self.import_text.clone(),
                    name: "Pasted config".into(),
                },
                ImportSource::Url => Action::HsvImportUrl(self.import_link.clone()),
            });
        }
        if button(
            ui,
            icons,
            gr.right() + 6.0,
            *y,
            None,
            "Cancel",
            "importCancel",
            true,
        )
        .1
        {
            self.import_source = None;
        }
        *y += 38.0;
    }

    fn close_finished_import(&mut self, view: &View) {
        let Some(at) = self.import_pending_serial else {
            return;
        };
        if view.hsv.serial == at {
            return;
        }
        self.import_pending_serial = None;
        if view.hsv.imported {
            self.import_source = None;
            self.import_text.clear();
            self.import_link.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn editor(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        current: ConfigEntry,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let ConfigEntry {
            id,
            name,
            kind,
            json,
            editable,
            server,
        } = current;
        let Some(json) = json.filter(Json::truthy) else {
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                if kind == "game" {
                    "The game's own look has no config to edit."
                } else {
                    "Loading..."
                },
                style::FAINT,
            ) + 8.0;
            self.work = None;
            return;
        };
        if !editable {
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                &format!("{name} is built in."),
                style::FAINT,
            ) + 4.0;
            if button(
                ui,
                icons,
                x,
                *y,
                Some(Icon::Copy),
                "Copy to edit",
                "copy",
                true,
            )
            .1
            {
                actions.push(Action::HsvAdd {
                    name: format!("{name} (copy)"),
                    json: json.clone(),
                    message: None,
                });
            }
            *y += 38.0;
        }
        self.reload_work_if_changed(&id, json, editable, actions);
        if editable && !server {
            self.name_row(ui, y, x, w, &id, &name, actions);
        }
        let mut changed = false;
        self.visual(ui, icons, y, x, w, view, s, &mut changed, actions);
        if changed {
            self.save_work(actions);
        }
        if !matches!(view.hsv.stats, StatsView::Ready(_) | StatsView::None) {
            actions.push(Action::HsvStats);
        }
    }

    fn reload_work_if_changed(
        &mut self,
        id: &str,
        json: Json,
        editable: bool,
        actions: &mut Vec<Action>,
    ) {
        let fresh = self
            .work
            .as_ref()
            .is_none_or(|w| w.id != id || w.stored != json);
        if !fresh {
            return;
        }
        let mut j = json.clone();
        if editable && e::canonical_keys(&mut j) > 0 {
            actions.push(Action::HsvEdit {
                id: id.to_owned(),
                json: j.clone(),
            });
        }
        self.work = Some(Work {
            id: id.to_owned(),
            json: j.clone(),
            stored: if editable { j } else { json },
            read_only: !editable,
        });
        self.raw_json = None;
    }

    #[allow(clippy::too_many_arguments)]
    fn name_row(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        id: &str,
        name: &str,
        actions: &mut Vec<Action>,
    ) {
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 30.0));
        ui.painter().text(
            pos2(x, r.center().y),
            Align2::LEFT_CENTER,
            "Name",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        if self.name_field.as_ref().is_none_or(|(i, _)| *i != id) {
            self.name_field = Some((id.to_owned(), name.to_owned()));
        }
        let fr = Rect::from_min_size(pos2(x + 70.0, *y), vec2(w - 70.0, 28.0));
        let (_, text) = self.name_field.as_mut().unwrap();
        let resp = field(ui, fr, text, Id::unique("hsv-name"), true);
        widgets::probe(ui, || "hsv:name".into(), fr, None);
        if resp.changed() {
            let n: String = text.chars().take(NAME_MAX_CHARS).collect();
            actions.push(Action::HsvRename {
                id: id.to_owned(),
                name: n,
            });
        }
        *y += 36.0;
    }

    fn save_work(&mut self, actions: &mut Vec<Action>) {
        if let Some(wk) = &mut self.work {
            if !wk.read_only {
                wk.stored = wk.json.clone();
                actions.push(Action::HsvEdit {
                    id: wk.id.clone(),
                    json: wk.json.clone(),
                });
            }
        }
    }
}
