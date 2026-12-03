//! The Hit scores tab: the configs list and the visual editor (web/hit-scores-ui.js, web/hsv-editor.js; the pure parts
//! in bsr_shell::hsvedit, the previews in hsvpreview.rs). Not ported: the BeatLeader account's configs (the login).

use std::collections::HashMap;

use bsr_shell::hsv;
use bsr_shell::hsvedit::{self as e, Ctx, Item, ListSpec, StyleValue};
use bsr_shell::json::{obj_remove, obj_set, Json};
use bsr_shell::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::hsvpreview::{score_opts, Preview, BG};
use super::icons::Icons;
use super::style::{self, font, rgba, Weight};
use super::widgets::{self, hint, pill, range, section, switch, text_width};
use super::{Action, View};
use crate::app::hsv_app::StatsView;

const REGION_TINTS: [Color32; 6] = [
    Color32::from_rgb(0x44, 0x52, 0x7a),
    Color32::from_rgb(0x5a, 0x4a, 0x7a),
    Color32::from_rgb(0x3f, 0x6e, 0x5e),
    Color32::from_rgb(0x76, 0x64, 0x3f),
    Color32::from_rgb(0x76, 0x42, 0x52),
    Color32::from_rgb(0x3f, 0x6a, 0x76),
];
const SIZES: [u32; 9] = [50, 70, 80, 100, 120, 150, 200, 250, 300];
const BAD_TYPES: [(&str, &str); 4] = [
    ("All", "Any bad cut"),
    ("WrongDirection", "Wrong direction"),
    ("WrongColor", "Wrong saber"),
    ("Bomb", "Bomb hit"),
];
const TABS: [(&str, &str); 6] = [
    ("scores", "Scores"),
    ("chains", "Chains"),
    ("parts", "Score parts"),
    ("misses", "Misses"),
    ("position", "Position"),
    ("advanced", "Advanced"),
];

/// The config being edited.
struct Work {
    id: String,
    json: Json,
    /// What the settings held when it was read or last saved.
    base: Json,
    ro: bool,
}

struct ChipDrag {
    /// The builder.
    key: String,
    range: [usize; 2],
    from: egui::Pos2,
    /// Moved past 6 px.
    active: bool,
    /// The gap it is over.
    gap: Option<usize>,
}

#[derive(Default)]
pub struct HsvUi {
    preview: Option<Result<Preview, String>>,
    creating: bool,
    new_name: String,
    new_pick: String,
    /// The import box: Some(true) paste, Some(false) a URL.
    import: Option<bool>,
    import_text: String,
    import_link: String,
    /// The message serial an import waits for.
    import_wait: Option<u32>,
    work: Option<Work>,
    tab: &'static str,
    region: HashMap<&'static str, usize>,
    zoom: HashMap<&'static str, bool>,
    /// The text builders' selections: key -> ([first, last], the text it belongs to).
    sel: HashMap<String, ([usize; 2], String)>,
    /// The selection's text field: (builder, its range, the text typed).
    edit_buf: Option<(String, [usize; 2], String)>,
    focus_edit: bool,
    chip_drag: Option<ChipDrag>,
    /// A boundary being dragged: (list, index, the threshold under the pointer).
    handle_drag: Option<(&'static str, usize, f64)>,
    /// Number fields being typed in: key -> text.
    nums: HashMap<String, String>,
    /// The local config's name field (id, text).
    name: Option<(String, String)>,
    /// The Advanced tab's JSON text and the JSON it was made from.
    raw: Option<(Json, String)>,
    raw_open: bool,
    rules_open: bool,
    /// The open dropdown's key (the highlight rows' preset select too).
    pub open_select: Option<String>,
}

fn list_mut<'a>(json: &'a mut Json, key: &str) -> Option<&'a mut Vec<Json>> {
    match json {
        Json::Obj(o) => o.iter_mut().find(|(k, _)| k == key).and_then(|(_, v)| {
            if let Json::Arr(a) = v {
                Some(a)
            } else {
                None
            }
        }),
        _ => None,
    }
}

fn child_mut<'a>(json: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match json {
        Json::Obj(o) => o.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

fn set(json: &mut Json, key: &str, v: Json) {
    if let Json::Obj(o) = json {
        obj_set(o, key, v);
    }
}

fn remove(json: &mut Json, key: &str) {
    if let Json::Obj(o) = json {
        obj_remove(o, key);
    }
}

fn text_of(item: &Json) -> String {
    item.get("text")
        .filter(|t| !matches!(t, Json::Null))
        .map_or_else(String::new, Json::to_js_string)
}

fn rgb_bytes(c: [f64; 4]) -> [u8; 3] {
    [0, 1, 2].map(|i| (c[i].clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn css(c: &[f64]) -> Color32 {
    let b = |i: usize| (c.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(b(0), b(1), b(2))
}

/// The colour input's new value as the page writes it: rgb from the hex, the 4th value kept.
fn write_color(item: &mut Json, rgb: [u8; 3]) {
    let fourth = item
        .get("color")
        .and_then(Json::as_array)
        .filter(|a| a.len() > 3)
        .map_or(Json::Num(1.0), |a| a[3].clone());
    let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    let c = e::from_hex(&hex);
    set(
        item,
        "color",
        Json::Arr(vec![
            Json::Num(c[0]),
            Json::Num(c[1]),
            Json::Num(c[2]),
            fourth,
        ]),
    );
}

fn opaque(c: [f64; 4]) -> [f64; 4] {
    [c[0], c[1], c[2], 1.0]
}

/// A .settingButton: an optional icon, the text.
fn button(
    ui: &egui::Ui,
    icons: &mut Icons,
    x: f32,
    y: f32,
    icon: Option<&str>,
    label: &str,
    id: &str,
    enabled: bool,
) -> (Rect, bool) {
    let f = font(13.0, Weight::Regular);
    let w = button_w(ui, label, icon.is_some());
    let r = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
    let resp = pill(ui, r, Id::unique(("hsv-btn", id)), "", false, 13.0);
    let tx = r.left()
        + 14.0
        + if let Some(i) = icon {
            icons.paint(
                ui,
                i,
                Rect::from_min_size(pos2(r.left() + 12.0, r.center().y - 7.0), vec2(14.0, 14.0)),
                if enabled { style::TEXT } else { style::FAINT },
            );
            21.0
        } else {
            0.0
        };
    ui.painter().text(
        pos2(tx, r.center().y),
        Align2::LEFT_CENTER,
        label,
        f,
        if enabled { style::TEXT } else { style::FAINT },
    );
    widgets::probe(ui, || format!("hsv:{id}"), r, None);
    (r, enabled && widgets::activated(&resp))
}

fn button_w(ui: &egui::Ui, label: &str, icon: bool) -> f32 {
    28.0 + text_width(ui, label, &font(13.0, Weight::Regular)) + if icon { 21.0 } else { 0.0 }
}

/// A row that wraps as the page's flex-wrap rows: each group after the last, or at the start of the next line when it
/// would pass the right edge.
struct Flow {
    x0: f32,
    right: f32,
    x: f32,
    y: f32,
    gap: f32,
    line: f32,
    first: bool,
}

impl Flow {
    fn new(x0: f32, right: f32, y: f32, gap: f32, line: f32) -> Flow {
        Flow {
            x0,
            right,
            x: x0,
            y,
            gap,
            line,
            first: true,
        }
    }

    /// Where a group `w` wide goes.
    fn place(&mut self, w: f32) -> egui::Pos2 {
        if !self.first {
            if self.x + self.gap + w > self.right {
                self.x = self.x0;
                self.y += self.line;
            } else {
                self.x += self.gap;
            }
        }
        self.first = false;
        let at = pos2(self.x, self.y);
        self.x += w;
        at
    }
}

fn h4(ui: &egui::Ui, pos: egui::Pos2, text: &str) -> f32 {
    ui.painter().text(
        pos,
        Align2::LEFT_TOP,
        text,
        font(13.0, Weight::Semibold),
        style::TEXT,
    );
    20.0
}

fn field(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &mut String,
    id: Id,
    enabled: bool,
) -> egui::Response {
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .font(font(13.0, Weight::Regular))
        .text_color(style::TEXT)
        .interactive(enabled)
        .margin(vec2(6.0, 4.0));
    ui.put(rect, te)
}

thread_local! {
    /// The open dropdown's box and list as this frame draws them (Ui::outside closes it on a press outside both).
    pub(super) static OPEN_PLACES: std::cell::RefCell<Vec<Rect>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A .settingSelect: the current option and a chevron; a click opens the list under it. Returns the chosen index.
pub fn dropdown(
    open: &mut Option<String>,
    ui: &egui::Ui,
    rect: Rect,
    key: &str,
    options: &[String],
    current: Option<usize>,
    enabled: bool,
) -> Option<usize> {
    let f = font(12.5, Weight::Regular);
    let is_open = open.as_deref() == Some(key);
    let resp = ui.interact(rect, Id::unique(("hsv-select", key)), Sense::CLICK);
    ui.painter().rect_filled(
        rect,
        9.0,
        if resp.hovered() || is_open {
            rgba(255, 255, 255, 0.07)
        } else {
            rgba(0, 0, 0, 0.35)
        },
    );
    ui.painter().rect_stroke(
        rect,
        9.0,
        Stroke::new(
            1.0,
            if is_open {
                rgba(232, 49, 125, 0.6)
            } else {
                style::BORDER
            },
        ),
        StrokeKind::Inside,
    );
    let shown = current
        .and_then(|i| options.get(i))
        .map_or("", String::as_str);
    ui.painter().text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        shown,
        f.clone(),
        if enabled { style::TEXT } else { style::FAINT },
    );
    let (cx, cy) = (rect.right() - 12.0, rect.center().y);
    ui.painter().line_segment(
        [pos2(cx - 3.0, cy - 1.5), pos2(cx, cy + 1.5)],
        Stroke::new(1.5, style::DIM),
    );
    ui.painter().line_segment(
        [pos2(cx, cy + 1.5), pos2(cx + 3.0, cy - 1.5)],
        Stroke::new(1.5, style::DIM),
    );
    widgets::probe(ui, || format!("hsv:select:{key}"), rect, None);
    if !enabled {
        return None;
    }
    if resp.clicked() {
        *open = if is_open { None } else { Some(key.to_owned()) };
    }
    let mut chosen = None;
    if is_open {
        let lh = 24.0;
        let list = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() + 4.0),
            vec2(rect.width().max(120.0), lh * options.len() as f32 + 8.0),
        );
        OPEN_PLACES.with(|p| p.borrow_mut().extend([rect, list]));
        egui::Area::new(Id::unique(("hsv-select-list", key)))
            .fixed_pos(list.min)
            .order(egui::Order::Tooltip)
            .interactable(true)
            .show(ui.ctx(), |ui| {
                let (list, _) = ui.allocate_exact_size(list.size(), Sense::CLICK);
                widgets::glass(ui, list, 9.0, Color32::from_rgb(0x1b, 0x1b, 0x22));
                for (i, text) in options.iter().enumerate() {
                    let or = Rect::from_min_size(
                        pos2(list.left() + 4.0, list.top() + 4.0 + i as f32 * lh),
                        vec2(list.width() - 8.0, lh),
                    );
                    let o = ui.interact(or, Id::unique(("hsv-option", key, i)), Sense::CLICK);
                    ui.painter().rect_filled(
                        or,
                        6.0,
                        if o.hovered() {
                            rgba(255, 255, 255, 0.1)
                        } else if Some(i) == current {
                            style::ACCENT_SOFT
                        } else {
                            Color32::TRANSPARENT
                        },
                    );
                    ui.painter().text(
                        pos2(or.left() + 8.0, or.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        f.clone(),
                        Color32::WHITE,
                    );
                    widgets::probe(ui, || format!("hsv:option:{key}:{i}"), or, None);
                    if o.clicked() {
                        chosen = Some(i);
                    }
                }
            });
        if chosen.is_some() {
            *open = None;
        }
    }
    chosen
}

/// The selected entry: (id, name, kind, its HSV JSON, editable).
fn entry(s: &Settings, id: &str) -> Option<(String, String, &'static str, Option<Json>, bool)> {
    if let Some(b) = e::BUILTINS.iter().find(|b| b.0 == id) {
        return Some((
            id.to_owned(),
            b.1.to_owned(),
            b.2,
            e::builtin_json(id),
            false,
        ));
    }
    let l = id.strip_prefix("local:")?;
    let item = s
        .get("hitScoreConfigs")?
        .as_array()?
        .iter()
        .find(|x| x.get("id").map(Json::to_js_string).as_deref() == Some(l))?
        .clone();
    Some((
        id.to_owned(),
        item.get("name").map(Json::to_js_string).unwrap_or_default(),
        "hsv",
        item.get("config").cloned(),
        true,
    ))
}

impl HsvUi {
    fn selected(s: &Settings) -> String {
        s.get("hitScoreConfig")
            .filter(|v| v.truthy())
            .map_or_else(|| "master".to_owned(), Json::to_js_string)
    }

    /// The Hit scores tab below its rows.
    #[allow(clippy::too_many_arguments)]
    pub fn tab(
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
        let row = |ui: &egui::Ui,
                   y: &mut f32,
                   id: &str,
                   name: &str,
                   tag: &str,
                   note: &str,
                   actions_w: f32|
         -> bool {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w - actions_w, 30.0));
            let resp = ui.interact(r, Id::unique(("hsv-item", id)), Sense::CLICK);
            let on = id == sel;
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
        };
        for b in e::BUILTINS {
            if row(ui, y, b.0, b.1, "built-in", b.3, 0.0) {
                actions.push(Action::HsvSelect(b.0.into()));
            }
        }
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
                r.state.name()
            };
            let ry = *y;
            if row(
                ui,
                y,
                &id,
                &name,
                tag,
                &hsv::state_description(r.state, r.config.as_ref()),
                72.0,
            ) {
                actions.push(Action::HsvSelect(id.clone()));
            }
            for (k, (icon, what)) in [("pen", "edit"), ("trash-can", "delete")]
                .into_iter()
                .enumerate()
            {
                let br =
                    Rect::from_min_size(pos2(x + w - 68.0 + k as f32 * 36.0, ry), vec2(30.0, 30.0));
                let resp = ui
                    .interact(br, Id::unique(("hsv-item-action", what, &id)), Sense::CLICK)
                    .on_hover_text(if k == 0 {
                        format!("Edit \"{name}\"")
                    } else {
                        format!("Delete \"{name}\" (Undo follows)")
                    });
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
                    icon,
                    Rect::from_center_size(br.center(), vec2(14.0, 14.0)),
                    style::TEXT,
                );
                widgets::probe(ui, || format!("hsv:{what}:{id}"), br, None);
                if resp.clicked() {
                    actions.push(if k == 0 {
                        Action::HsvSelect(id.clone())
                    } else {
                        Action::HsvDelete(id.clone())
                    });
                }
            }
        }
        if let Some(name) = &view.hsv.shared {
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
        *y += 4.0;
        let mut bx = x;
        for (icon, label, id, tip) in [
            (
                "plus",
                "New",
                "new",
                "A new config: name it and pick what it starts from",
            ),
            (
                "file-import",
                "File",
                "file",
                "Import a HitScoreVisualizer config file (.json, .hsv, .hsvconfig)",
            ),
            ("copy", "Paste", "paste", "Paste a config's JSON"),
            (
                "link",
                "URL",
                "url",
                "A config's URL, or a BeatLeader config id / link",
            ),
            (
                "file-export",
                "Export",
                "export",
                "Save the selected config as HitScoreVisualizer JSON",
            ),
        ] {
            let f = font(13.0, Weight::Regular);
            if bx + 49.0 + text_width(ui, label, &f) > x + w {
                bx = x;
                *y += 36.0;
            }
            let (r, clicked) = button(ui, icons, bx, *y, Some(icon), label, id, true);
            let _ = ui
                .interact(r, Id::unique(("hsv-btn-tip", id)), Sense::hover())
                .on_hover_text(tip);
            if clicked {
                match id {
                    "new" => {
                        self.creating = true;
                        self.new_name = "My config".into();
                        self.new_pick = String::new();
                    }
                    "file" => {
                        actions.push(Action::FileDialog(crate::platform::FileDialog::ImportHsv))
                    }
                    "paste" => self.import = Some(true),
                    "url" => self.import = Some(false),
                    _ => actions.push(Action::HsvExport),
                }
            }
            bx = r.right() + 6.0;
        }
        *y += 38.0;
        if let Some(paste) = self.import {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, if paste { 120.0 } else { 30.0 }));
            let id = Id::unique(("hsv-import", paste));
            if paste {
                let te = egui::TextEdit::multiline(&mut self.import_text)
                    .id(id)
                    .font(egui::FontId::monospace(12.0))
                    .hint_text("{ \"majorVersion\": 3, ... }")
                    .desired_rows(6);
                ui.put(r, te);
            } else {
                let te = egui::TextEdit::singleline(&mut self.import_link)
                    .id(id)
                    .font(font(13.0, Weight::Regular))
                    .hint_text("https://... or a BeatLeader config id / ?hsvConfig= link");
                ui.put(r, te);
            }
            widgets::probe(ui, || "hsv:importField".into(), r, None);
            *y = r.bottom() + 6.0;
            let (gr, go) = button(ui, icons, x, *y, None, "Import", "importGo", true);
            if go {
                self.import_wait = Some(view.hsv.serial);
                actions.push(if paste {
                    Action::HsvImportText {
                        text: self.import_text.clone(),
                        name: "Pasted config".into(),
                    }
                } else {
                    Action::HsvImportUrl(self.import_link.clone())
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
                self.import = None;
            }
            *y += 38.0;
        }
        // An import that went through closes the box.
        if let Some(at) = self.import_wait {
            if view.hsv.serial != at {
                self.import_wait = None;
                if view.hsv.imported {
                    self.import = None;
                    self.import_text.clear();
                    self.import_link.clear();
                }
            }
        }
        if let Some((text, error, undo)) = &view.hsv.message {
            let c = if *error {
                Color32::from_rgb(0xff, 0x8a, 0x8a)
            } else {
                style::DIM
            };
            let h = hint(ui, pos2(x, *y), w - if *undo { 60.0 } else { 0.0 }, text, c);
            widgets::probe(
                ui,
                || "hsv:message".into(),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                Some(*error),
            );
            if *undo {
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
        *y += 10.0;
        section(ui, pos2(x, *y), "BeatLeader");
        *y += 22.0;
        *y += hint(
            ui,
            pos2(x, *y),
            w,
            "Log in on BeatLeader to keep your configs in your profile (not in the app yet).",
            style::FAINT,
        ) + 8.0;
        *y += 10.0;
        section(ui, pos2(x, *y), "Editor");
        *y += 22.0;
        let current = entry(s, &sel).or_else(|| entry(s, "master"));
        if self.creating {
            self.start_dialog(ui, icons, y, x, w, current.as_ref(), actions);
        }
        let Some((id, name, kind, json, editable)) = current else {
            return;
        };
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
            if button(ui, icons, x, *y, Some("copy"), "Copy to edit", "copy", true).1 {
                actions.push(Action::HsvAdd {
                    name: format!("{name} (copy)"),
                    json: json.clone(),
                    message: None,
                });
            }
            *y += 38.0;
        }
        // The working copy is read again when the selection or the stored JSON changed.
        let fresh = self
            .work
            .as_ref()
            .is_none_or(|w| w.id != id || w.base != json);
        if fresh {
            let mut j = json.clone();
            if editable && e::canonical_keys(&mut j) > 0 {
                actions.push(Action::HsvEdit {
                    id: id.clone(),
                    json: j.clone(),
                });
            }
            self.work = Some(Work {
                id: id.clone(),
                json: j.clone(),
                base: if editable { j } else { json },
                ro: !editable,
            });
            self.raw = None;
        }
        if editable {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, 30.0));
            ui.painter().text(
                pos2(x, r.center().y),
                Align2::LEFT_CENTER,
                "Name",
                font(13.0, Weight::Regular),
                style::TEXT,
            );
            if self.name.as_ref().is_none_or(|(i, _)| *i != id) {
                self.name = Some((id.clone(), name.clone()));
            }
            let fr = Rect::from_min_size(pos2(x + 70.0, *y), vec2(w - 70.0, 28.0));
            let (_, text) = self.name.as_mut().unwrap();
            let resp = field(ui, fr, text, Id::unique("hsv-name"), true);
            widgets::probe(ui, || "hsv:name".into(), fr, None);
            if resp.changed() {
                let n: String = text.chars().take(64).collect();
                actions.push(Action::HsvRename {
                    id: id.clone(),
                    name: n,
                });
            }
            *y += 36.0;
        }
        let mut changed = false;
        self.visual(ui, icons, y, x, w, view, s, &mut changed, actions);
        if changed {
            if let Some(wk) = &mut self.work {
                if !wk.ro {
                    wk.base = wk.json.clone();
                    actions.push(Action::HsvEdit {
                        id: wk.id.clone(),
                        json: wk.json.clone(),
                    });
                }
            }
        }
        if !matches!(view.hsv.stats, StatsView::Ready(_))
            && !matches!(view.hsv.stats, StatsView::None)
        {
            actions.push(Action::HsvStats);
        }
    }

    /// A new config's name and what it starts from.
    #[allow(clippy::too_many_arguments)]
    fn start_dialog(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        current: Option<&(String, String, &'static str, Option<Json>, bool)>,
        actions: &mut Vec<Action>,
    ) {
        let cur = current.and_then(|c| {
            (c.2 == "hsv")
                .then_some(())
                .and(c.3.as_ref())
                .map(|j| (c.1.as_str(), j))
        });
        let points = e::start_points(cur);
        if !points.iter().any(|p| p.id == self.new_pick) {
            self.new_pick = points[0].id.to_owned();
        }
        let top = *y;
        *y += 8.0;
        *y += h4(ui, pos2(x + 10.0, *y), "A new config");
        ui.painter().text(
            pos2(x + 10.0, *y + 14.0),
            Align2::LEFT_CENTER,
            "Name",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let fr = Rect::from_min_size(pos2(x + 80.0, *y), vec2(w - 90.0, 28.0));
        let resp = field(ui, fr, &mut self.new_name, Id::unique("hsv-new-name"), true);
        widgets::probe(ui, || "hsv:newName".into(), fr, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        *y += 36.0;
        ui.painter().text(
            pos2(x + 10.0, *y),
            Align2::LEFT_TOP,
            "Start from",
            font(12.0, Weight::Regular),
            style::DIM,
        );
        *y += 20.0;
        let cards: Vec<(String, &str, &str, bool)> = points
            .iter()
            .map(|p| {
                (
                    format!("start:{}", p.id),
                    p.name.as_str(),
                    p.note,
                    p.id == self.new_pick,
                )
            })
            .collect();
        if let (Some(k), _) = self.mode_grid(ui, x + 10.0, y, w - 20.0, &cards, false, true) {
            self.new_pick = points[k].id.to_owned();
        }
        *y += 4.0;
        let (cr, create) = button(ui, icons, x + 10.0, *y, None, "Create", "create", true);
        if create || enter {
            let p = points
                .iter()
                .find(|p| p.id == self.new_pick)
                .unwrap_or(&points[0]);
            let n: String = self.new_name.trim().chars().take(64).collect();
            let n = if n.is_empty() {
                "My config".to_owned()
            } else {
                n
            };
            self.creating = false;
            actions.push(Action::HsvAdd {
                name: n.clone(),
                json: p.json.clone(),
                message: Some(format!("Created \"{n}\" from {}.", p.name)),
            });
        }
        if button(
            ui,
            icons,
            cr.right() + 6.0,
            *y,
            None,
            "Cancel",
            "createCancel",
            true,
        )
        .1
        {
            self.creating = false;
        }
        *y += 40.0;
        ui.painter().rect_stroke(
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y - 4.0)),
            10.0,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        *y += 8.0;
    }

    /// Cards on the page's .hsvModes grid (columns at least 118 px wide, a row as tall as its tallest card): the preview
    /// (112:44) when `preview`, then the wrapped name and description. `cards`: (probe id, name, description, selected).
    /// Returns the clicked card and each card's preview rect.
    #[allow(clippy::type_complexity)]
    fn mode_grid(
        &self,
        ui: &egui::Ui,
        x: f32,
        y: &mut f32,
        w: f32,
        cards: &[(String, &str, &str, bool)],
        preview: bool,
        enabled: bool,
    ) -> (Option<usize>, Vec<Rect>) {
        const MIN_W: f32 = 118.0;
        const GAP: f32 = 5.0;
        const PAD: f32 = 6.0;
        let cols = (((w + GAP) / (MIN_W + GAP)).floor() as usize).clamp(1, cards.len().max(1));
        let cw = (w - GAP * (cols as f32 - 1.0)) / cols as f32;
        let inner = (cw - 2.0 * PAD).max(10.0);
        let ph = if preview {
            (inner * 44.0 / 112.0).round()
        } else {
            0.0
        };
        let galleys: Vec<_> = cards
            .iter()
            .map(|(_, name, desc, _)| {
                (
                    ui.painter().layout(
                        name.to_string(),
                        font(12.0, Weight::Semibold),
                        style::TEXT,
                        inner,
                    ),
                    ui.painter().layout(
                        desc.to_string(),
                        font(10.5, Weight::Regular),
                        style::FAINT,
                        inner,
                    ),
                )
            })
            .collect();
        let mut clicked = None;
        let mut previews = Vec::with_capacity(cards.len());
        let mut top = *y;
        for (row, chunk) in galleys.chunks(cols).enumerate() {
            let h = chunk
                .iter()
                .map(|(n, d)| {
                    PAD + if preview { ph + 3.0 } else { 0.0 } + n.size().y + 3.0 + d.size().y + PAD
                })
                .fold(0.0, f32::max);
            for (c, (n, d)) in chunk.iter().enumerate() {
                let k = row * cols + c;
                let (id, _, _, on) = &cards[k];
                let r = Rect::from_min_size(pos2(x + c as f32 * (cw + GAP), top), vec2(cw, h));
                let resp = ui.interact(r, Id::unique(("hsv-card", id.as_str())), Sense::CLICK);
                ui.painter().rect_filled(
                    r,
                    10.0,
                    if *on {
                        style::ACCENT_SOFT
                    } else if resp.hovered() && enabled {
                        rgba(255, 255, 255, 0.08)
                    } else {
                        rgba(255, 255, 255, 0.04)
                    },
                );
                ui.painter().rect_stroke(
                    r,
                    10.0,
                    Stroke::new(
                        1.0,
                        if *on {
                            rgba(232, 49, 125, 0.6)
                        } else {
                            style::BORDER
                        },
                    ),
                    StrokeKind::Inside,
                );
                let mut ty = r.top() + PAD;
                if preview {
                    previews.push(Rect::from_min_size(
                        pos2(r.left() + PAD, ty),
                        vec2(inner, ph),
                    ));
                    ty += ph + 3.0;
                }
                ui.painter()
                    .galley(pos2(r.left() + PAD, ty), n.clone(), style::TEXT);
                ty += n.size().y + 3.0;
                ui.painter()
                    .galley(pos2(r.left() + PAD, ty), d.clone(), style::FAINT);
                widgets::probe(ui, || format!("hsv:card:{id}"), r, Some(*on));
                if enabled && resp.clicked() {
                    clicked = Some(k);
                }
            }
            top += h + GAP;
        }
        *y = top;
        (clicked, previews)
    }

    fn preview(&mut self, ctx: &egui::Context) -> Option<&Preview> {
        if self.preview.is_none() {
            self.preview = Some(Preview::new(ctx));
            if let Some(Err(e)) = &self.preview {
                eprintln!("hit score previews: {e}");
            }
        }
        self.preview.as_ref().and_then(|p| p.as_ref().ok())
    }

    #[allow(clippy::too_many_arguments)]
    fn visual(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        view: &View,
        s: &Settings,
        changed: &mut bool,
        actions: &mut Vec<Action>,
    ) {
        if self.tab.is_empty() {
            self.tab = "scores";
        }
        let italics = s.get("hitScoreItalics") != Some(&Json::Bool(false));
        let Some(wk) = self.work.as_ref() else { return };
        let ro = wk.ro;
        let json = wk.json.clone();
        let r = hsv::load_config(&json);
        let problems = if r.config.is_some() {
            e::explain(&json)
        } else {
            Vec::new()
        };
        let top = *y;
        *y += 8.0;
        let mut fix = None;
        if r.usable && problems.is_empty() {
            *y += hint(
                ui,
                pos2(x + 10.0, *y),
                w - 20.0,
                "✓ Ready: HitScoreVisualizer takes this config as it is.",
                Color32::from_rgb(0x7d, 0xe0, 0x9a),
            ) + 6.0;
        } else {
            if r.config.is_none() {
                let why = r
                    .error
                    .clone()
                    .unwrap_or_else(|| hsv::state_description(r.state, None));
                *y += hint(
                    ui,
                    pos2(x + 10.0, *y),
                    w - 20.0,
                    &format!(
                        "HitScoreVisualizer can’t read this config: {why}. Fix it under Advanced."
                    ),
                    Color32::from_rgb(0xff, 0x9a, 0x9a),
                ) + 6.0;
            }
            for (k, p) in problems.iter().enumerate() {
                let bw = if ro {
                    0.0
                } else {
                    text_width(ui, p.label, &font(13.0, Weight::Regular)) + 36.0
                };
                let h = hint(
                    ui,
                    pos2(x + 10.0, *y + 4.0),
                    w - 30.0 - bw,
                    &p.message,
                    Color32::from_rgb(0xff, 0xc0, 0x80),
                );
                if !ro
                    && button(
                        ui,
                        icons,
                        x + w - 10.0 - bw,
                        *y,
                        None,
                        p.label,
                        &format!("fix:{k}"),
                        true,
                    )
                    .1
                {
                    fix = Some(p.fix.clone());
                }
                *y += h.max(30.0) + 4.0;
            }
            if r.config.is_some() && problems.is_empty() {
                *y += hint(
                    ui,
                    pos2(x + 10.0, *y),
                    w - 20.0,
                    &hsv::state_description(r.state, r.config.as_ref()),
                    style::DIM,
                ) + 6.0;
            }
            let own: Vec<String> = if r.config.is_some() {
                if r.warnings.is_empty() {
                    vec![hsv::state_description(r.state, r.config.as_ref())]
                } else {
                    r.warnings.clone()
                }
            } else {
                vec![r.error.clone().unwrap_or_default()]
            };
            let hr = Rect::from_min_size(pos2(x + 10.0, *y), vec2(w - 20.0, 18.0));
            let resp = ui.interact(hr, Id::unique("hsv-rules"), Sense::CLICK);
            ui.painter().text(
                hr.left_center(),
                Align2::LEFT_CENTER,
                format!(
                    "{} What HitScoreVisualizer says",
                    if self.rules_open { "▾" } else { "▸" }
                ),
                font(11.5, Weight::Semibold),
                style::DIM,
            );
            if resp.clicked() {
                self.rules_open = !self.rules_open;
            }
            *y += 20.0;
            if self.rules_open {
                for o in own {
                    *y += hint(ui, pos2(x + 22.0, *y), w - 32.0, &o, style::FAINT) + 2.0;
                }
            }
            *y += 4.0;
        }
        let ok = r.usable && problems.is_empty();
        ui.painter().rect_stroke(
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
            10.0,
            Stroke::new(
                1.0,
                if ok {
                    rgba(125, 224, 154, 0.35)
                } else {
                    rgba(255, 192, 128, 0.35)
                },
            ),
            StrokeKind::Inside,
        );
        widgets::probe(
            ui,
            || "hsv:problems".into(),
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
            Some(ok),
        );
        *y += 10.0;
        if let Some(f) = fix {
            if let Some(wk) = &mut self.work {
                e::apply_fix(&mut wk.json, &f);
                *changed = true;
            }
        }
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            "Preview",
            font(12.5, Weight::Semibold),
            style::TEXT,
        );
        let cap = ui.painter().layout(
            if ro {
                "sample hit scores"
            } else {
                "sample hit scores (the scene shows your changes too)"
            }
            .to_owned(),
            font(11.0, Weight::Regular),
            style::FAINT,
            (w - 56.0).max(40.0),
        );
        let cap_h = cap.size().y;
        ui.painter()
            .galley(pos2(x + 56.0, *y + 1.0), cap, style::FAINT);
        *y += (cap_h + 6.0).max(20.0);
        let config = r.config.clone();
        let cells: Vec<(String, &str)> = e::SAMPLE_CUTS
            .iter()
            .enumerate()
            .map(|(i, s)| (i.to_string(), s.0))
            .chain([
                ("head".to_owned(), "chain head"),
                ("link".to_owned(), "chain link"),
                ("bad".to_owned(), "bad cut"),
                ("miss".to_owned(), "miss"),
            ])
            .collect();
        let (cw, ch) = (88.0, 56.0);
        let per = (((w + 6.0) / (cw + 6.0)).floor() as usize).max(1);
        let strip_top = *y;
        let ctx = ui.ctx().clone();
        if let Some(p) = self.preview(&ctx) {
            for (k, (key, label)) in cells.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(
                        x + (k % per) as f32 * (cw + 6.0),
                        *y + (k / per) as f32 * (ch + 20.0),
                    ),
                    vec2(cw, ch),
                );
                let painter = ui.painter();
                match &config {
                    None => p.draw_text(
                        painter,
                        r,
                        "?",
                        [0.5, 0.5, 0.5, 1.0],
                        &score_opts(italics),
                        240.0,
                        4.0,
                        Some(BG),
                    ),
                    Some(c) if key == "bad" || key == "miss" => {
                        match hsv::pick_display(c, key, true, 0.0, 0.0) {
                            Some(d) => p.draw_text(
                                painter,
                                r,
                                d.text.as_deref().unwrap_or(""),
                                opaque(d.color),
                                &bsr_shell::hit_scores::hsv_text(),
                                120.0,
                                4.0,
                                Some(BG),
                            ),
                            None => p.draw_sprite(painter, r, key == "bad", Some(BG)),
                        }
                    }
                    Some(c) => {
                        let d = match key.as_str() {
                            "head" => e::sample_details(70.0, 15.0, 0.0, "chainHead", 0.12),
                            "link" => e::sample_details(0.0, 0.0, 0.0, "chainLink", 0.12),
                            k => {
                                let s = e::SAMPLE_CUTS[k.parse::<usize>().unwrap_or(0)];
                                e::sample_details(
                                    s.1,
                                    s.2,
                                    s.3,
                                    "normal",
                                    0.06 + (115.0 - s.1 - s.2 - s.3) * 0.008,
                                )
                            }
                        };
                        let (text, color) = hsv::judge(c, &d);
                        p.draw_text(
                            painter,
                            r,
                            &text,
                            opaque(color),
                            &score_opts(italics),
                            240.0,
                            4.0,
                            Some(BG),
                        );
                    }
                }
                ui.painter().rect_stroke(
                    r,
                    6.0,
                    Stroke::new(1.0, style::BORDER),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    pos2(r.center().x, r.bottom() + 2.0),
                    Align2::CENTER_TOP,
                    *label,
                    font(10.5, Weight::Regular),
                    style::FAINT,
                );
            }
        }
        *y += cells.len().div_ceil(per) as f32 * (ch + 20.0) + 4.0;
        widgets::probe(
            ui,
            || "hsv:strip".into(),
            Rect::from_min_max(pos2(x, strip_top), pos2(x + w, *y)),
            None,
        );
        let labels: Vec<&str> = TABS.iter().map(|t| t.1).collect();
        let chosen = TABS.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        let (seg, c) = widgets::segmented_wrap(
            ui,
            pos2(x, *y),
            Id::unique("hsv-tabs"),
            &labels,
            chosen,
            false,
            12.0,
            w,
        );
        if let Some(i) = c {
            self.tab = TABS[i].0;
        }
        *y = seg.bottom() + 12.0;
        let stats = match &view.hsv.stats {
            StatsView::Ready(s) => Some(s.clone()),
            _ => None,
        };
        let pending = matches!(view.hsv.stats, StatsView::Pending);
        match self.tab {
            "scores" => {
                self.modes(ui, y, x, w, italics, changed);
                self.list_editor(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "judgments",
                    stats.as_deref(),
                    pending,
                    italics,
                    changed,
                );
                *y += h4(ui, pos2(x, *y), "While the after-cut swing is rated");
                self.toggle_row(
                    ui,
                    y,
                    x,
                    w,
                    "doIntermediateUpdates",
                    true,
                    "Update the text as the swing goes on",
                    changed,
                );
                self.toggle_row(
                    ui,
                    y,
                    x,
                    w,
                    "assumeMaxPostSwing",
                    false,
                    "Count the after-cut points as full at first",
                    changed,
                );
            }
            "chains" => {
                self.list_editor(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "chainHeadJudgments",
                    stats.as_deref(),
                    pending,
                    italics,
                    changed,
                );
                self.chain_link(ui, icons, y, x, w, italics, changed);
            }
            "parts" => {
                *y += hint(ui, pos2(x, *y), w, "A score text can show judgments of the score’s parts (the “… judgment” chips, with “Your format”). Each part has its own regions here; leave a part out and it shows nothing.", style::FAINT) + 8.0;
                for key in [
                    "beforeCutAngleJudgments",
                    "accuracyJudgments",
                    "afterCutAngleJudgments",
                    "timeDependenceJudgments",
                ] {
                    self.list_editor(
                        ui,
                        icons,
                        y,
                        x,
                        w,
                        key,
                        stats.as_deref(),
                        pending,
                        italics,
                        changed,
                    );
                }
                self.timing(ui, y, x, w, changed);
            }
            "misses" => {
                self.displays(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "missDisplays",
                    "Misses",
                    "randomizeMissDisplays",
                    false,
                    stats.as_deref(),
                    changed,
                );
                self.displays(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "badCutDisplays",
                    "Bad cuts and bomb hits",
                    "randomizeBadCutDisplays",
                    true,
                    stats.as_deref(),
                    changed,
                );
            }
            "position" => self.position(ui, y, x, w, changed),
            _ => self.advanced(ui, icons, y, x, w, changed, actions),
        }
    }

    fn toggle_row(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &str,
        def: bool,
        label: &str,
        changed: &mut bool,
    ) {
        let Some(wk) = &mut self.work else { return };
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 34.0));
        widgets::row(ui, r, label);
        let on = wk.json.get(key).and_then(Json::as_bool).unwrap_or(def);
        let sr = Rect::from_min_size(
            pos2(r.right() - 48.0, r.center().y - 12.0),
            vec2(38.0, 24.0),
        );
        let resp = ui.interact(r, Id::unique(("hsv-toggle-row", key)), Sense::CLICK);
        let sw = switch(ui, sr, Id::unique(("hsv-toggle", key)), on);
        widgets::probe(ui, || format!("hsv:switch:{key}"), sr, Some(on));
        if !wk.ro && (resp.clicked() || sw.clicked()) {
            set(&mut wk.json, key, Json::Bool(!on));
            *changed = true;
        }
        *y += 36.0;
    }

    /// The display modes as cards, each with its own preview.
    fn modes(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        italics: bool,
        changed: &mut bool,
    ) {
        *y += h4(ui, pos2(x, *y), "What a hit score shows");
        let Some(json) = self.work.as_ref().map(|wk| wk.json.clone()) else {
            return;
        };
        let ro = self.work.as_ref().is_some_and(|wk| wk.ro);
        let cur = json
            .get("displayMode")
            .filter(|v| v.truthy())
            .map_or_else(|| "none".to_owned(), Json::to_js_string)
            .to_lowercase();
        let ctx = ui.ctx().clone();
        let cards: Vec<(String, &str, &str, bool)> = e::MODES
            .iter()
            .map(|(name, plain, desc)| {
                (
                    format!("mode:{name}"),
                    *plain,
                    *desc,
                    cur == name.to_lowercase(),
                )
            })
            .collect();
        let (clicked, rects) = self.mode_grid(ui, x, y, w, &cards, true, !ro);
        let pick = clicked.map(|k| e::MODES[k].0);
        for ((name, _, _), pr) in e::MODES.iter().zip(rects) {
            if let Some(p) = self.preview(&ctx) {
                let mut j = json.clone();
                set(&mut j, "displayMode", Json::str(name));
                if let Some(c) = hsv::load_config(&j).config {
                    let s = e::SAMPLE_CUTS[2];
                    let (text, color) =
                        hsv::judge(&c, &e::sample_details(s.1, s.2, s.3, "normal", 0.12));
                    p.draw_text(
                        ui.painter(),
                        pr,
                        &text,
                        opaque(color),
                        &score_opts(italics),
                        200.0,
                        3.0,
                        Some(BG),
                    );
                }
            }
        }
        *y += 1.0;
        if let (Some(m), Some(wk)) = (pick, &mut self.work) {
            set(&mut wk.json, "displayMode", Json::str(m));
            *changed = true;
        }
    }

    /// A score list's bar (the replay's cuts as a histogram over the regions), its notes and the selected region's editor.
    #[allow(clippy::too_many_arguments)]
    fn list_editor(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &'static str,
        stats: Option<&crate::app::hsv_app::HsvStats>,
        pending: bool,
        italics: bool,
        changed: &mut bool,
    ) {
        let l = e::list_spec(key);
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            l.title,
            font(13.0, Weight::Semibold),
            style::TEXT,
        );
        let hint_h = hint(ui, pos2(x, *y + 18.0), w - 100.0, l.hint, style::FAINT);
        let head_y = *y;
        *y += 18.0 + hint_h + 6.0;
        let Some(list) = wk
            .json
            .get(key)
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
        else {
            let label = l.token.and_then(e::token).map_or("", |t| t.1);
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                &if l.colored {
                    "No regions.".to_owned()
                } else {
                    format!("Left out: the “{label}” part shows nothing.")
                },
                style::FAINT,
            ) + 4.0;
            if !ro
                && button(
                    ui,
                    icons,
                    x,
                    *y,
                    None,
                    "Add regions",
                    &format!("addRegions:{key}"),
                    true,
                )
                .1
            {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, key, Json::Arr(vec![e::new_region(l)]));
                    *changed = true;
                }
            }
            *y += 44.0;
            return;
        };
        let values = stats.map(|s| s.values(l.cuts, l.value));
        let zoom = *self.zoom.entry(key).or_insert(true);
        let v = e::view_of(l, &list, values.as_deref(), zoom);
        if v.zoomable {
            let label = if v.zoomed { "Whole range" } else { "Zoom in" };
            let f = font(12.0, Weight::Regular);
            let zr = Rect::from_min_size(
                pos2(x + w - text_width(ui, label, &f) - 20.0, head_y),
                vec2(text_width(ui, label, &f) + 20.0, 24.0),
            );
            if widgets::activated(&pill(
                ui,
                zr,
                Id::unique(("hsv-zoom", key)),
                label,
                false,
                12.0,
            )) {
                self.zoom.insert(key, !v.zoomed);
            }
            widgets::probe(ui, || format!("hsv:zoom:{key}"), zr, Some(v.zoomed));
        }
        let mut sel = self
            .region
            .get(key)
            .copied()
            .filter(|i| *i < list.len())
            .unwrap_or(0);
        if list.is_empty() {
            sel = usize::MAX;
        }
        let hist = Rect::from_min_size(pos2(x, *y), vec2(w, 30.0));
        let bar = Rect::from_min_size(pos2(x, hist.bottom() + 2.0), vec2(w, 28.0));
        let pct = |val: f64| {
            bar.left() + ((((val - v.min) / v.step / v.cells).clamp(0.0, 1.0)) as f32) * bar.width()
        };
        let cell_at = |px: f32, round: bool| {
            let f = (((px - bar.left()) / bar.width().max(1.0)).clamp(0.0, 1.0)) as f64 * v.cells;
            let k = if round { f.round() } else { f.floor() }.min(v.cells - 1.0);
            e::cell_value(&v, k)
        };
        let color_of = |val: f64| e::color_at(&list, val);
        // The histogram: one bin per cell, sqrt-scaled.
        if let Some(vals) = &values {
            let mut counts = vec![0usize; v.cells.max(1.0) as usize];
            for val in vals {
                if *val < v.min {
                    continue;
                }
                let k = (((*val - v.min) / v.step + 1e-9).floor() as usize).min(counts.len() - 1);
                counts[k] += 1;
            }
            let top = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
            let bw = hist.width() / counts.len() as f32;
            for (k, c) in counts.iter().enumerate() {
                if *c == 0 {
                    continue;
                }
                let bh = ((*c as f32 / top).sqrt() * (hist.height() - 2.0)).max(2.0);
                let col = if l.colored {
                    css(&color_of(e::cell_value(&v, k as f64)))
                } else {
                    rgba(255, 255, 255, 0.75)
                };
                let inset = if bw > 3.0 { 0.5 } else { 0.0 };
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        pos2(hist.left() + k as f32 * bw + inset, hist.bottom() - bh),
                        vec2((bw - 2.0 * inset).max(1.0), bh),
                    ),
                    0.0,
                    col,
                );
            }
        }
        ui.painter()
            .rect_filled(bar, 6.0, rgba(255, 255, 255, 0.04));
        let regs = e::regions(&list, l.max);
        let count = |from: f64, to: f64| {
            values
                .as_ref()
                .map(|vals| vals.iter().filter(|x| **x >= from && **x < to).count())
        };
        let label_in = |ui: &egui::Ui, r: Rect, texts: &[String]| {
            let f = font(10.5, Weight::Semibold);
            if let Some(t) = texts
                .iter()
                .find(|t| text_width(ui, t, &f) + 6.0 < r.width())
            {
                ui.painter()
                    .text(r.center(), Align2::CENTER_CENTER, t, f, Color32::WHITE);
            }
        };
        let low = regs.first().map_or(f64::INFINITY, |r| r.from);
        if low > v.min {
            let r = Rect::from_min_max(bar.min, pos2(pct(low), bar.bottom()));
            ui.painter().rect_filled(r, 6.0, rgba(255, 255, 255, 0.06));
            let n = count(f64::NEG_INFINITY, low);
            label_in(
                ui,
                r,
                &n.map_or_else(
                    || vec!["none".to_owned()],
                    |n| vec![format!("none · {n}"), n.to_string()],
                ),
            );
        }
        let mut select = None;
        let mut split = None;
        for (k, r) in regs.iter().enumerate() {
            if r.to <= v.min {
                continue;
            }
            let rr =
                Rect::from_min_max(pos2(pct(r.from), bar.top()), pos2(pct(r.to), bar.bottom()));
            let item = &list[r.index];
            if l.colored {
                let c = css(&color_of(r.from));
                if item.get("fade").is_some_and(Json::truthy) && r.index > 0 {
                    let c2 = css(&hsv::read_color(list[r.index - 1].get("color")));
                    let mut m = egui::Mesh::default();
                    let i0 = m.vertices.len() as u32;
                    for (p, c) in [
                        (rr.left_top(), c),
                        (rr.right_top(), c2),
                        (rr.left_bottom(), c),
                        (rr.right_bottom(), c2),
                    ] {
                        m.vertices.push(egui::epaint::Vertex {
                            pos: p,
                            uv: egui::epaint::WHITE_UV,
                            color: c,
                        });
                    }
                    m.indices
                        .extend_from_slice(&[i0, i0 + 1, i0 + 2, i0 + 2, i0 + 1, i0 + 3]);
                    ui.painter().add(egui::Shape::mesh(m));
                } else {
                    ui.painter().rect_filled(rr, 0.0, c);
                }
            } else {
                ui.painter()
                    .rect_filled(rr, 0.0, REGION_TINTS[k % REGION_TINTS.len()]);
            }
            let n = count(r.from, r.to);
            let from = if r.from < v.min {
                "◂".to_owned()
            } else {
                e::fmt(r.from, l)
            };
            let dark = l.colored && {
                let c = color_of(r.from);
                0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] > 0.6
            };
            let f = font(10.5, Weight::Semibold);
            let texts = n.map_or_else(
                || vec![from.clone()],
                |n| vec![format!("{from} · {n}"), n.to_string()],
            );
            if let Some(t) = texts
                .iter()
                .find(|t| text_width(ui, t, &f) + 6.0 < rr.width())
            {
                ui.painter().text(
                    rr.center(),
                    Align2::CENTER_CENTER,
                    t,
                    f,
                    if dark {
                        Color32::from_rgb(0x10, 0x10, 0x18)
                    } else {
                        Color32::WHITE
                    },
                );
            }
            if r.index == sel {
                ui.painter().rect_stroke(
                    rr.shrink(1.0),
                    2.0,
                    Stroke::new(2.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
            let resp = ui.interact(rr, Id::unique(("hsv-region", key, r.index)), Sense::CLICK);
            let upper = if r.index > 0 {
                if l.step >= 1.0 {
                    format!(
                        " to {}",
                        e::fmt(e::to_number(list[r.index - 1].get("threshold")) - 1.0, l)
                    )
                } else {
                    format!(
                        " to below {}",
                        e::fmt(e::to_number(list[r.index - 1].get("threshold")), l)
                    )
                }
            } else {
                String::new()
            };
            let resp = resp.on_hover_text(format!(
                "{} and up{upper}{}",
                e::fmt(r.from, l),
                n.map_or(String::new(), |n| format!(
                    ": {n} cut{}",
                    if n == 1 { "" } else { "s" }
                ))
            ));
            widgets::probe(
                ui,
                || format!("hsv:region:{key}:{}", r.index),
                rr,
                Some(r.index == sel),
            );
            if resp.double_clicked() && !ro {
                if let Some(p) = resp.interact_pointer_pos() {
                    let val = cell_at(p.x, false);
                    if val > r.from && val < r.to {
                        split = Some((r.index, val));
                    }
                }
            } else if resp.clicked() {
                select = Some(r.index);
            }
        }
        // The boundaries: each region's start in view.
        let mut moved = None;
        if !ro {
            for r in &regs {
                if r.from < v.min || r.from > v.max {
                    continue;
                }
                let hx = pct(r.from);
                let hr = Rect::from_center_size(
                    pos2(hx, bar.center().y),
                    vec2(10.0, bar.height() + 8.0),
                );
                let resp = ui.interact(hr, Id::unique(("hsv-handle", key, r.index)), Sense::DRAG);
                let dragging = self.handle_drag.filter(|d| d.0 == key && d.1 == r.index);
                let shown = dragging.map_or(hx, |d| pct(d.2));
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        pos2(shown, bar.center().y),
                        vec2(4.0, bar.height() + 6.0),
                    ),
                    2.0,
                    Color32::WHITE,
                );
                ui.painter().rect_stroke(
                    Rect::from_center_size(
                        pos2(shown, bar.center().y),
                        vec2(4.0, bar.height() + 6.0),
                    ),
                    2.0,
                    Stroke::new(1.0, rgba(0, 0, 0, 0.5)),
                    StrokeKind::Outside,
                );
                widgets::probe(ui, || format!("hsv:handle:{key}:{}", r.index), hr, None);
                // A boundary is a slider of the keyboard focus (a press takes no focus): the arrows move it a step
                // (Shift: five).
                let keys = super::focus::item(
                    ui,
                    Id::unique(("hsv-handle", key, r.index)),
                    hr,
                    2.0,
                    false,
                );
                let d: f64 = keys
                    .0
                    .iter()
                    .map(|k| match k {
                        super::focus::Key::Left | super::focus::Key::Down => -1.0,
                        super::focus::Key::Right | super::focus::Key::Up => 1.0,
                        _ => 0.0,
                    })
                    .sum();
                if !keys.0.is_empty()
                    && super::focus::PROBE_KEYS.load(std::sync::atomic::Ordering::Relaxed)
                {
                    println!(
                        "{}",
                        serde_json::json!({"event": "hsvKeys", "handle": format!("{key}:{}", r.index), "keys": format!("{:?}", keys.0), "from": r.from, "step": l.step})
                    );
                }
                if d != 0.0 && moved.is_none() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    let next = e::move_threshold(
                        &list,
                        r.index,
                        r.from + d * l.step * if shift { 5.0 } else { 1.0 },
                        l.step,
                    );
                    if e::to_number(next[r.index].get("threshold"))
                        != e::to_number(list[r.index].get("threshold"))
                    {
                        moved = Some(next);
                    }
                }
                if resp.dragged() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        let next = e::move_threshold(&list, r.index, cell_at(p.x, true), l.step);
                        let t = e::to_number(next[r.index].get("threshold"));
                        self.handle_drag = Some((key, r.index, t));
                        let tip = e::fmt(t, l);
                        ui.painter().text(
                            pos2(pct(t), bar.top() - 2.0),
                            Align2::CENTER_BOTTOM,
                            tip,
                            font(11.0, Weight::Semibold),
                            Color32::WHITE,
                        );
                    }
                }
                if resp.drag_stopped() {
                    if let Some((_, i, t)) = self.handle_drag.take() {
                        if t != e::to_number(list[i].get("threshold")) {
                            moved = Some(e::move_threshold(&list, i, t, l.step));
                        }
                    }
                }
            }
        }
        // The value under the pointer.
        if self.handle_drag.is_none() {
            if let Some(p) = ui
                .ctx()
                .pointer_hover_pos()
                .filter(|p| bar.contains(*p) || hist.contains(*p))
            {
                let val = cell_at(p.x, false);
                let i = e::region_at(&list, val);
                let n = values.as_ref().map(|vals| {
                    vals.iter()
                        .filter(|x| {
                            if l.step >= 1.0 {
                                bsr_shell::mapview::js_round(**x) == val
                            } else {
                                **x >= val && **x < val + l.step
                            }
                        })
                        .count()
                });
                let tip = format!(
                    "{}{}{}",
                    e::fmt(val, l),
                    n.map_or(String::new(), |n| format!(
                        " · {n} cut{}",
                        if n == 1 { "" } else { "s" }
                    )),
                    if i < 0 { " · no region" } else { "" }
                );
                let f = font(11.0, Weight::Semibold);
                let tw = text_width(ui, &tip, &f) + 10.0;
                let tx = (pct(val + v.step / 2.0) - tw / 2.0).clamp(bar.left(), bar.right() - tw);
                let tr = Rect::from_min_size(pos2(tx, hist.top() - 2.0), vec2(tw, 18.0));
                ui.painter().rect_filled(tr, 6.0, rgba(0, 0, 0, 0.85));
                ui.painter()
                    .text(tr.center(), Align2::CENTER_CENTER, tip, f, Color32::WHITE);
            }
        }
        widgets::probe(ui, || format!("hsv:bar:{key}"), bar, Some(v.zoomed));
        let sy = bar.bottom() + 3.0;
        let mut ticks = vec![v.min];
        ticks.extend(
            regs.iter()
                .filter(|r| r.from > v.min && r.from <= v.max)
                .map(|r| r.from),
        );
        let mut last = f32::NEG_INFINITY;
        for t in ticks {
            let p = (pct(t) - bar.left()) / bar.width() * 100.0;
            if p - last < 7.0 || p > 93.0 {
                continue;
            }
            ui.painter().text(
                pos2(pct(t), sy),
                if p == 0.0 {
                    Align2::LEFT_TOP
                } else {
                    Align2::CENTER_TOP
                },
                e::fmt(t, l),
                font(10.0, Weight::Regular),
                style::FAINT,
            );
            last = p;
        }
        ui.painter().text(
            pos2(bar.right(), sy),
            Align2::RIGHT_TOP,
            e::fmt(v.max, l),
            font(10.0, Weight::Regular),
            style::FAINT,
        );
        *y = sy + 16.0;
        if !ro {
            *y += hint(ui, pos2(x, *y), w, "Drag a white boundary to move it, double-click inside a region to split it there, click a region to edit it below.", style::FAINT) + 4.0;
        }
        if let Some(note) = e::coverage(Some(&Json::Arr(list.clone())), l.min, l.colored) {
            *y += hint(ui, pos2(x, *y), w, &note, style::FAINT) + 4.0;
        }
        if let Some(vals) = &values {
            let what = if l.gameplay == Some("chainHead") {
                "chain head cuts"
            } else {
                "cuts"
            };
            let below = if v.zoomed {
                vals.iter().filter(|x| **x < v.min).count()
            } else {
                0
            };
            let t = if vals.is_empty() {
                format!("This replay has no {what} to show.")
            } else {
                format!("Above the bar: this replay’s {} {what}; each region shows how many fall in it{}.", vals.len(), if below > 0 { format!(" ({below} below {}, off the zoomed bar)", e::fmt(v.min, l)) } else { String::new() })
            };
            *y += hint(ui, pos2(x, *y), w, &t, style::FAINT) + 4.0;
        } else if pending {
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                "Counting this replay’s cuts...",
                style::FAINT,
            ) + 4.0;
        }
        if !ro
            && list.is_empty()
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                "Add a region",
                &format!("addRegion:{key}"),
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                if let Some(a) = list_mut(&mut wk.json, key) {
                    a.push(e::new_region(l));
                }
                *changed = true;
            }
        }
        if list.is_empty() && !ro {
            *y += 38.0;
        }
        if let Some(i) = select {
            self.region.insert(key, i);
            sel = i;
        }
        let mut next = moved;
        if let Some((i, val)) = split {
            next = Some(e::split_region(&list, i, val));
        }
        if let Some(nl) = next {
            if let Some(wk) = &mut self.work {
                set(&mut wk.json, key, Json::Arr(nl));
                *changed = true;
            }
            return;
        }
        if sel < list.len() {
            self.region_editor(ui, icons, y, x, w, key, l, sel, italics, changed);
        }
        if !ro
            && !l.colored
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                "Leave this part out",
                &format!("leave:{key}"),
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                remove(&mut wk.json, key);
                *changed = true;
            }
        }
        if !ro && !l.colored {
            *y += 38.0;
        }
        *y += 10.0;
    }

    /// The region's start, Split / Remove, its colour, opacity and fade, its text.
    #[allow(clippy::too_many_arguments)]
    fn region_editor(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &'static str,
        l: &'static ListSpec,
        i: usize,
        italics: bool,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        let json = wk.json.clone();
        let Some(list) = json.get(key).and_then(Json::as_array).map(<[Json]>::to_vec) else {
            return;
        };
        let item = list[i].clone();
        let (mid, can_split, upper) = e::region_numbers(l, &list, i);
        let top = *y;
        *y += 6.0;
        let f = font(13.0, Weight::Regular);
        let label = if i == 0 {
            "Top region: from"
        } else {
            "Region from"
        };
        let lw = text_width(ui, label, &f);
        let mut flow = Flow::new(x + 10.0, x + w - 10.0, *y, 8.0, 34.0);
        let at = flow.place(lw + 8.0 + 64.0);
        ui.painter().text(
            pos2(at.x, at.y + 14.0),
            Align2::LEFT_CENTER,
            label,
            f.clone(),
            style::TEXT,
        );
        let nr = Rect::from_min_size(pos2(at.x + lw + 8.0, at.y), vec2(64.0, 28.0));
        let th = e::to_number(item.get("threshold"));
        let nk = format!("{key}:{i}:threshold");
        if let Some(v) = self.number(ui, nr, &nk, th, !ro) {
            if let Some(wk) = &mut self.work {
                set(
                    &mut wk.json,
                    key,
                    Json::Arr(e::move_threshold(&list, i, v, l.step)),
                );
                *changed = true;
            }
        }
        widgets::probe(ui, || "hsv:threshold".into(), nr, None);
        let at = flow.place(text_width(ui, &upper, &f));
        ui.painter().text(
            pos2(at.x, at.y + 14.0),
            Align2::LEFT_CENTER,
            &upper,
            f.clone(),
            style::DIM,
        );
        if !ro {
            let at = flow.place(button_w(ui, "Split", false));
            let (_, s) = button(ui, icons, at.x, at.y, None, "Split", "split", can_split);
            if s {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, key, Json::Arr(e::split_region(&list, i, mid)));
                    *changed = true;
                }
            }
            let removable = list.len() > usize::from(l.colored);
            let at = if removable {
                flow.place(button_w(ui, "Remove", false))
            } else {
                pos2(0.0, 0.0)
            };
            if removable && button(ui, icons, at.x, at.y, None, "Remove", "removeRegion", true).1 {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, key, Json::Arr(e::remove_region(&list, i)));
                    self.region.insert(key, i.saturating_sub(1));
                    *changed = true;
                }
            }
        }
        *y = flow.y + 36.0;
        if l.colored {
            let col = hsv::read_color(item.get("color"));
            let mut rgb = rgb_bytes(col);
            ui.painter().text(
                pos2(x + 10.0, *y + 14.0),
                Align2::LEFT_CENTER,
                "Color",
                f.clone(),
                style::TEXT,
            );
            let cr = Rect::from_min_size(pos2(x + 60.0, *y + 2.0), vec2(40.0, 24.0));
            widgets::probe(ui, || "hsv:color".into(), cr, None);
            let picked = !ro && widgets::colour_input(ui, cr, &mut rgb);
            if ro {
                ui.painter().rect_filled(
                    cr.shrink2(vec2(4.0, 2.0)),
                    4.0,
                    Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                );
            }
            if picked {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        write_color(&mut a[i], rgb);
                    }
                    *changed = true;
                }
            }
            // The row wraps: the colour, the opacity, then the fade.
            let right = x + w - 10.0;
            let (mut cx, mut cy) = (x + 100.0, *y);
            let mut place = |gw: f32| {
                if cx + 12.0 + gw > right {
                    cx = x + 10.0;
                    cy += 30.0;
                } else {
                    cx += 12.0;
                }
                let at = pos2(cx, cy);
                cx += gw;
                at
            };
            let pct_w = text_width(ui, "100%", &font(11.0, Weight::Regular));
            let at = place(152.0 + pct_w);
            self.opacity(ui, at, key, i, None, &text_of(&item), ro, changed);
            // Fade into the region above.
            let above = (i > 0).then(|| hsv::read_color(list[i - 1].get("color")));
            let label = if above.is_some() {
                "fade into"
            } else {
                "fade (not the top region)"
            };
            let lf = font(12.0, Weight::Regular);
            let lw = text_width(ui, label, &lf);
            let at = place(38.0 + 6.0 + lw + if above.is_some() { 20.0 } else { 0.0 });
            *y = cy;
            let fade = item.get("fade").is_some_and(Json::truthy);
            let fr = Rect::from_min_size(pos2(at.x, *y + 3.0), vec2(38.0, 22.0));
            let sw = switch(ui, fr, Id::unique(("hsv-fade", key, i)), fade);
            widgets::probe(ui, || "hsv:fade".into(), fr, Some(fade));
            ui.painter().text(
                pos2(fr.right() + 6.0, *y + 14.0),
                Align2::LEFT_CENTER,
                label,
                lf,
                if above.is_some() {
                    style::TEXT
                } else {
                    style::FAINT
                },
            );
            if let Some(a) = above {
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        pos2(fr.right() + 6.0 + lw + 6.0, *y + 7.0),
                        vec2(14.0, 14.0),
                    ),
                    3.0,
                    css(&a),
                );
            }
            if sw.clicked() && !ro && above.is_some() {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        set(&mut a[i], "fade", Json::Bool(!fade));
                    }
                    *changed = true;
                }
            }
            *y += 34.0;
        }
        let ctx_name = if l.td {
            Ctx::Td
        } else if l.colored {
            e::ctx_for(&json)
        } else {
            Ctx::Plain
        };
        if l.colored && ctx_name == Ctx::Plain {
            *y += hint(ui, pos2(x + 10.0, *y), w - 20.0, "In this display mode the text shows as written: the score’s parts are filled in only with “Your format”.", style::FAINT) + 4.0;
        }
        let at = l.min.max(l.max.min(e::to_number(item.get("threshold"))));
        let caption = if l.colored {
            format!("Its text, at {}", e::fmt(at, l))
        } else {
            "Its text".to_owned()
        };
        let bkey = format!("{key}:{i}");
        let json2 = json.clone();
        let gameplay: &'static str = l.gameplay.unwrap_or("normal");
        let preview = move |p: &Preview, painter: &egui::Painter, r: Rect, text: &str| {
            if l.colored {
                let mut j = json2.clone();
                if let Some(a) = list_mut(&mut j, key) {
                    set(&mut a[i], "text", Json::str(text));
                }
                if let Some(c) = hsv::load_config(&j).config {
                    let (t, color) = hsv::judge(&c, &e::sample_at(at, gameplay, 0.12));
                    p.draw_text(
                        painter,
                        r,
                        &t,
                        opaque(color),
                        &score_opts(italics),
                        300.0,
                        6.0,
                        Some(BG),
                    );
                }
            } else {
                let t = if l.td {
                    e::td_preview(text, &json2)
                } else {
                    text.to_owned()
                };
                p.draw_text(
                    painter,
                    r,
                    &t,
                    [1.0; 4],
                    &score_opts(italics),
                    300.0,
                    6.0,
                    Some(BG),
                );
            }
        };
        if let Some(t) = self.text_builder(
            ui,
            icons,
            y,
            x + 10.0,
            w - 20.0,
            &bkey,
            &text_of(&item),
            ctx_name,
            &caption,
            ro,
            &preview,
        ) {
            if let Some(wk) = &mut self.work {
                if let Some(a) = list_mut(&mut wk.json, key) {
                    set(&mut a[i], "text", Json::Str(t));
                }
                *changed = true;
            }
        }
        *y += 6.0;
        ui.painter().rect_stroke(
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
            10.0,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        *y += 8.0;
    }

    /// A number field: the value while not typed in, the typed text otherwise; Some(value) on Enter / leaving it.
    fn number(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        key: &str,
        value: f64,
        enabled: bool,
    ) -> Option<f64> {
        let id = Id::unique(("hsv-num", key));
        let focused = ui.memory(|m| m.has_focus(id));
        let mut text = if focused {
            self.nums
                .get(key)
                .cloned()
                .unwrap_or_else(|| bsr_shell::json::js_number(value))
        } else {
            bsr_shell::json::js_number(value)
        };
        let resp = field(ui, r, &mut text, id, enabled);
        self.nums.insert(key.to_owned(), text.clone());
        if resp.lost_focus() {
            self.nums.remove(key);
            let v = e::to_number(Some(&Json::Str(text)));
            if v.is_finite() && v != value {
                return Some(v);
            }
        }
        None
    }

    /// A leading <alpha=#xx> tag as a slider (0..255).
    #[allow(clippy::too_many_arguments)]
    fn opacity(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        key: &str,
        i: usize,
        single: Option<&str>,
        text: &str,
        ro: bool,
        changed: &mut bool,
    ) {
        let value = e::opacity_of(text);
        ui.painter().text(
            pos2(at.x, at.y + 14.0),
            Align2::LEFT_CENTER,
            "opacity",
            font(12.0, Weight::Regular),
            style::DIM,
        );
        let sr = Rect::from_min_size(pos2(at.x + 50.0, at.y + 3.0), vec2(96.0, 22.0));
        let id = Id::unique(("hsv-opacity", key, i));
        widgets::probe(ui, || "hsv:opacity".into(), sr, None);
        let nv = range(ui, sr, id, value, 0.0, 255.0, 1.0);
        ui.painter().text(
            pos2(sr.right() + 6.0, at.y + 14.0),
            Align2::LEFT_CENTER,
            format!("{}%", ((value / 255.0) * 100.0).round()),
            font(11.0, Weight::Regular),
            style::DIM,
        );
        if let (Some(v), false) = (nv, ro) {
            let t = e::with_opacity(text, v as u32);
            if let Some(wk) = &mut self.work {
                match single {
                    Some(k) => {
                        if let Some(d) = child_mut(&mut wk.json, k) {
                            set(d, "text", Json::Str(t));
                        }
                    }
                    None => {
                        if let Some(a) = list_mut(&mut wk.json, key) {
                            set(&mut a[i], "text", Json::Str(t));
                        }
                    }
                }
                *changed = true;
            }
        }
    }

    /// The text's parts as chips (click / shift-click selects, a drag moves, Delete removes, Alt + arrows move), the
    /// selection's text, the tokens to add, the styles, the preview. Returns the new text when it changed.
    #[allow(clippy::too_many_arguments)]
    fn text_builder(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &str,
        text: &str,
        ctx: Ctx,
        caption: &str,
        ro: bool,
        preview: &dyn Fn(&Preview, &egui::Painter, Rect, &str),
    ) -> Option<String> {
        let allowed = ctx.tokens();
        let mut items = e::parse(text, ctx);
        let mut sel = self
            .sel
            .get(key)
            .filter(|(r, t)| t == text && r[1] < items.len())
            .map(|(r, _)| *r);
        let mut out: Option<String> = None;
        let f = font(12.0, Weight::Regular);
        let chips_id = Id::unique(("hsv-chips", key));
        let top = *y;
        let mut cx = x + 6.0;
        let mut cy = *y + 6.0;
        let mut rects = Vec::new();
        for it in &items {
            let known = !matches!(it, Item::Tok(v) if !allowed.contains(&v.as_str()));
            let label = if known || !matches!(it, Item::Tok(_)) {
                let l = e::label(it);
                if l.is_empty() {
                    "␣".to_owned()
                } else {
                    l
                }
            } else {
                format!("%{}", it.value())
            };
            let cw = text_width(ui, &label, &f) + 16.0;
            if cx + cw > x + w - 6.0 && cx > x + 6.0 {
                cx = x + 6.0;
                cy += 28.0;
            }
            rects.push((
                Rect::from_min_size(pos2(cx, cy), vec2(cw, 24.0)),
                label,
                known,
            ));
            cx += cw + 4.0;
        }
        let chips_h = (cy + 28.0 + 6.0 - top).max(36.0);
        let area = Rect::from_min_size(pos2(x, top), vec2(w, chips_h));
        let area_resp = ui.interact(area, chips_id, Sense::CLICK);
        // The chips' box and each chip take the keyboard focus in order.
        let chip_id = |k: usize| Id::unique(("hsv-chip", key, k));
        let box_keys = super::focus::item(ui, chips_id, area, 8.0, area_resp.clicked());
        if !box_keys.0.is_empty()
            && super::focus::PROBE_KEYS.load(std::sync::atomic::Ordering::Relaxed)
        {
            println!(
                "{}",
                serde_json::json!({"event": "hsvKeys", "chips": key, "keys": format!("{:?}", box_keys.0), "selection": format!("{sel:?}")})
            );
        }
        let focused = super::focus::focused()
            .is_some_and(|f| f == chips_id || (0..rects.len()).any(|k| f == chip_id(k)));
        let mut move_keys: Vec<super::focus::Key> = box_keys
            .0
            .iter()
            .filter(|k| matches!(k, super::focus::Key::AltLeft | super::focus::Key::AltRight))
            .cloned()
            .collect();
        ui.painter().rect_filled(area, 8.0, rgba(0, 0, 0, 0.25));
        ui.painter().rect_stroke(
            area,
            8.0,
            Stroke::new(
                1.0,
                if focused {
                    rgba(232, 49, 125, 0.5)
                } else {
                    style::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        widgets::probe(ui, || format!("hsv:chips:{key}"), area, Some(focused));
        if items.is_empty() {
            ui.painter().text(
                pos2(x + 10.0, top + chips_h / 2.0),
                Align2::LEFT_CENTER,
                if ro {
                    "Empty"
                } else {
                    "Empty: add parts below."
                },
                f.clone(),
                style::FAINT,
            );
        }
        let shift = ui.input(|i| i.modifiers.shift);
        for (k, (r, label, known)) in rects.iter().enumerate() {
            let it = &items[k];
            let on = sel.is_some_and(|s| k >= s[0] && k <= s[1]);
            let resp = ui.interact(*r, chip_id(k), Sense::CLICK | Sense::DRAG);
            let chip_keys = super::focus::item(ui, chip_id(k), *r, 6.0, resp.clicked());
            // A chip's keydown bubbles to the box: Alt + arrows move the selection from a chip too.
            move_keys.extend(
                chip_keys
                    .0
                    .iter()
                    .filter(|k| {
                        matches!(k, super::focus::Key::AltLeft | super::focus::Key::AltRight)
                    })
                    .cloned(),
            );
            let (bg, fg) = match it {
                Item::Tok(_) if *known => (rgba(142, 84, 233, 0.35), Color32::WHITE),
                Item::Tok(_) => (rgba(255, 255, 255, 0.06), style::FAINT),
                Item::Tag(_) => (rgba(64, 160, 200, 0.28), style::TEXT),
                Item::Text(_) => (rgba(255, 255, 255, 0.1), style::TEXT),
            };
            ui.painter().rect_filled(
                *r,
                6.0,
                if resp.hovered() {
                    bg.gamma_multiply(1.4)
                } else {
                    bg
                },
            );
            if on {
                ui.painter().rect_stroke(
                    *r,
                    6.0,
                    Stroke::new(2.0, style::ACCENT),
                    StrokeKind::Inside,
                );
            }
            ui.painter()
                .text(r.center(), Align2::CENTER_CENTER, label, f.clone(), fg);
            widgets::probe(ui, || format!("hsv:chip:{key}:{k}"), *r, Some(on));
            if resp.drag_started() && !ro {
                let range = sel.filter(|s| k >= s[0] && k <= s[1]).unwrap_or([k, k]);
                self.chip_drag = Some(ChipDrag {
                    key: key.to_owned(),
                    range,
                    from: resp.interact_pointer_pos().unwrap_or(r.center()),
                    active: false,
                    gap: None,
                });
            }
            // Enter / Space on a focused chip clicks it.
            if resp.clicked() || chip_keys.activate() {
                sel = match sel {
                    Some(s) if shift => Some([s[0].min(k), s[1].max(k)]),
                    Some(s) if s == [k, k] => None,
                    _ => Some([k, k]),
                };
            }
        }
        // A chip dragged to a gap.
        let gap_at = |p: egui::Pos2| -> usize {
            for (k, (r, _, _)) in rects.iter().enumerate() {
                if p.y < r.top() - 3.0 {
                    return k;
                }
                if p.y <= r.bottom() + 3.0 && p.x < r.center().x {
                    return k;
                }
            }
            rects.len()
        };
        let mut drop = None;
        if let Some(d) = self.chip_drag.as_mut().filter(|d| d.key == key) {
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                if !d.active && p.distance(d.from) >= 6.0 {
                    d.active = true;
                }
                if d.active {
                    let g = gap_at(p);
                    d.gap = Some(g);
                    if let Some((r, _, _)) = rects.get(g.min(rects.len().saturating_sub(1))) {
                        let mx = if g < rects.len() {
                            r.left() - 2.0
                        } else {
                            r.right() + 1.0
                        };
                        ui.painter().line_segment(
                            [pos2(mx, r.top()), pos2(mx, r.bottom())],
                            Stroke::new(2.0, style::ACCENT),
                        );
                    }
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                if d.active {
                    drop = d.gap.map(|g| (d.range, g));
                }
                self.chip_drag = None;
            }
        }
        let move_to =
            |items: &mut Vec<Item>, s0: usize, s1: usize, gap: usize| -> Option<[usize; 2]> {
                if gap > items.len() || (gap >= s0 && gap <= s1 + 1) {
                    return None;
                }
                let block: Vec<Item> = items[s0..=s1].to_vec();
                let mut rest: Vec<Item> = items[..s0].to_vec();
                rest.extend_from_slice(&items[s1 + 1..]);
                let at = if gap > s1 { gap - block.len() } else { gap };
                let mut next = rest[..at].to_vec();
                next.extend(block.iter().cloned());
                next.extend_from_slice(&rest[at..]);
                *items = next;
                Some([at, at + block.len() - 1])
            };
        let remove_range = |items: &mut Vec<Item>, s: [usize; 2]| {
            let doomed: Vec<Item> = items[s[0]..=s[1]].to_vec();
            for t in doomed {
                if let Some(k) = items.iter().position(|x| *x == t) {
                    *items = e::remove_item(items, k);
                }
            }
        };
        if let Some((r, g)) = drop {
            if let Some(ns) = move_to(&mut items, r[0], r[1], g) {
                sel = Some(ns);
                out = Some(e::serialize(&items, ctx));
            }
        }
        // Delete / Backspace on the box removes the selection; Alt + arrows move it one place, the focus then on its
        // first chip.
        if !ro {
            let del = box_keys.0.contains(&super::focus::Key::Delete);
            let left = move_keys.contains(&super::focus::Key::AltLeft);
            let right = move_keys.contains(&super::focus::Key::AltRight);
            if let (true, Some(s)) = (del, sel) {
                remove_range(&mut items, s);
                sel = None;
                out = Some(e::serialize(&items, ctx));
            } else if let (true, Some(s)) = (left || right, sel) {
                let gap = if left {
                    s[0].checked_sub(1)
                } else {
                    Some(s[1] + 2)
                };
                if let Some(ns) = gap.and_then(|g| move_to(&mut items, s[0], s[1], g)) {
                    sel = Some(ns);
                    out = Some(e::serialize(&items, ctx));
                    super::focus::focus_on(chip_id(ns[0]));
                }
            }
        }
        *y = top + chips_h + 6.0;
        if let (Some(s), false) = (sel, ro) {
            let one = (s[0] == s[1]).then(|| items[s[0]].clone());
            let plain = matches!(one, Some(Item::Text(_)));
            let initial = if plain {
                one.as_ref().map_or(String::new(), |i| i.value().to_owned())
            } else {
                e::serialize(&items[s[0]..=s[1]], ctx)
            };
            if self
                .edit_buf
                .as_ref()
                .is_none_or(|(k, r, _)| k != key || *r != s)
            {
                self.edit_buf = Some((key.to_owned(), s, initial));
            }
            let label = if plain { "Text" } else { "Format text" };
            ui.painter().text(
                pos2(x, *y + 14.0),
                Align2::LEFT_CENTER,
                label,
                font(12.0, Weight::Regular),
                style::DIM,
            );
            let fr = Rect::from_min_size(pos2(x + 82.0, *y), vec2(w - 82.0 - 90.0, 28.0));
            let fid = Id::unique(("hsv-edit", key));
            let (_, _, buf) = self.edit_buf.as_mut().unwrap();
            let resp = field(ui, fr, buf, fid, true);
            widgets::probe(ui, || "hsv:editField".into(), fr, None);
            if std::mem::take(&mut self.focus_edit) {
                resp.request_focus();
            }
            if resp.changed() {
                let v = buf.clone();
                let parts = if plain {
                    if v.is_empty() {
                        Vec::new()
                    } else {
                        vec![Item::Text(v)]
                    }
                } else {
                    e::parse(&v, ctx)
                };
                let n = parts.len();
                let mut next = items[..s[0]].to_vec();
                next.extend(parts);
                next.extend_from_slice(&items[s[1] + 1..]);
                items = next;
                sel = (n > 0).then(|| [s[0], s[0] + n - 1]);
                if let (Some(ns), Some(b)) = (sel, self.edit_buf.as_mut()) {
                    b.1 = ns;
                }
                out = Some(e::serialize(&items, ctx));
            }
            if button(
                ui,
                icons,
                fr.right() + 8.0,
                *y,
                None,
                "Remove",
                "removeParts",
                true,
            )
            .1
            {
                remove_range(&mut items, s);
                sel = None;
                out = Some(e::serialize(&items, ctx));
            }
            *y += 34.0;
        }
        if !ro {
            let mut insert: Option<Item> = None;
            let af = font(11.5, Weight::Regular);
            ui.painter().text(
                pos2(x, *y + 12.0),
                Align2::LEFT_CENTER,
                "Add",
                font(12.0, Weight::Regular),
                style::DIM,
            );
            let mut ax = x + 40.0;
            let mut adds: Vec<(String, Item, &str)> =
                vec![("text".into(), Item::Text("text".into()), "text")];
            for t in &allowed {
                if *t == "%" {
                    continue;
                }
                adds.push((
                    e::token(t).map_or(String::new(), |x| x.1.to_owned()),
                    Item::Tok((*t).to_owned()),
                    t,
                ));
            }
            if !allowed.contains(&"n") {
                adds.push(("line break".into(), Item::Text("\n".into()), "br"));
            }
            for (label, item, id) in adds {
                let bw = text_width(ui, &label, &af) + 14.0;
                if ax + bw > x + w {
                    ax = x + 40.0;
                    *y += 26.0;
                }
                let r = Rect::from_min_size(pos2(ax, *y), vec2(bw, 22.0));
                let resp = ui.interact(r, Id::unique(("hsv-add", key, id)), Sense::CLICK);
                let tok = matches!(item, Item::Tok(_));
                ui.painter().rect_filled(
                    r,
                    6.0,
                    if resp.hovered() {
                        rgba(255, 255, 255, 0.16)
                    } else if tok {
                        rgba(142, 84, 233, 0.22)
                    } else {
                        rgba(255, 255, 255, 0.07)
                    },
                );
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    &label,
                    af.clone(),
                    style::TEXT,
                );
                // Probe names unique without case (the proofs' readers may fold it).
                widgets::probe(
                    ui,
                    || {
                        if id.chars().any(|c| c.is_ascii_uppercase()) {
                            format!("hsv:add:{}-upper", id.to_lowercase())
                        } else {
                            format!("hsv:add:{id}")
                        }
                    },
                    r,
                    None,
                );
                if resp.clicked() {
                    insert = Some(item);
                }
                ax += bw + 4.0;
            }
            *y += 28.0;
            if let Some(it) = insert {
                let at = sel.map_or(items.len(), |s| s[1] + 1);
                let focus = matches!(&it, Item::Text(v) if v != "\n");
                items = e::insert_item(&items, at, it);
                sel = Some([at, at]);
                self.focus_edit = focus;
                self.edit_buf = None;
                out = Some(e::serialize(&items, ctx));
            }
            let mut flow = Flow::new(x, x + w, *y, 6.0, 32.0);
            let at = flow.place(130.0);
            ui.painter().text(
                pos2(at.x, at.y + 13.0),
                Align2::LEFT_CENTER,
                "Style",
                font(12.0, Weight::Regular),
                style::DIM,
            );
            let range_of =
                |sel: Option<[usize; 2]>, n: usize| sel.unwrap_or([0, n.saturating_sub(1)]);
            let mut style: Option<(&str, StyleValue)> = None;
            // The size: the selected size tag's, else the one in effect at the selection's start.
            let size_tag = sel.and_then(|s| {
                if s[0] != s[1] {
                    return None;
                }
                let Item::Tag(v) = &items[s[0]] else {
                    return None;
                };
                let t = e::tag_info(v);
                if t.name != "size" {
                    return None;
                }
                if t.close {
                    usize::try_from(e::partner(&items, s[0])).ok()
                } else {
                    Some(s[0])
                }
            });
            let size_value = match size_tag {
                Some(k) => e::tag_info(items[k].value()).value,
                None if !items.is_empty() => e::size_at(&items, range_of(sel, items.len())[0]),
                None => None,
            };
            let mut options: Vec<String> = SIZES.iter().map(|v| format!("{v}%")).collect();
            options.push("no size".into());
            let current = size_value
                .as_ref()
                .and_then(|v| v.strip_suffix('%').and_then(|n| n.parse::<f64>().ok()))
                .and_then(|n| SIZES.iter().position(|s| f64::from(*s) == n));
            let shown_custom = size_value.is_some() && current.is_none();
            let sr = Rect::from_min_size(pos2(at.x + 44.0, at.y), vec2(86.0, 26.0));
            if shown_custom {
                options.push(size_value.clone().unwrap_or_default());
            }
            let cur_idx = if shown_custom {
                Some(options.len() - 1)
            } else {
                current
            };
            if let Some(k) = dropdown(
                &mut self.open_select,
                ui,
                sr,
                &format!("{key}:size"),
                &options,
                cur_idx,
                !items.is_empty(),
            ) {
                if k <= SIZES.len() {
                    let v = SIZES.get(k).copied();
                    match (size_tag, v) {
                        (Some(t), Some(v)) => {
                            items[t] = Item::Tag(format!("<size={v}%>"));
                            out = Some(e::serialize(&items, ctx));
                        }
                        (_, v) => {
                            style = Some((
                                "size",
                                v.map_or(StyleValue::None, |v| StyleValue::Num(f64::from(v))),
                            ))
                        }
                    }
                }
            }
            let at = flow.place(124.0);
            let mut sx = at.x;
            for (name, label, title) in [
                ("b", "B", "Bold"),
                ("i", "I", "Italic"),
                ("u", "U", "Underline"),
                ("s", "S", "Strikethrough"),
            ] {
                let r = Rect::from_min_size(pos2(sx, at.y), vec2(28.0, 26.0));
                let rg = range_of(sel, items.len());
                let wrapped = !items.is_empty() && e::wrapped_by(&items, rg[0], rg[1], name);
                let resp = ui
                    .interact(r, Id::unique(("hsv-style", key, name)), Sense::CLICK)
                    .on_hover_text(title);
                ui.painter().rect_filled(
                    r,
                    6.0,
                    if wrapped {
                        style::ACCENT_SOFT
                    } else if resp.hovered() {
                        rgba(255, 255, 255, 0.14)
                    } else {
                        rgba(255, 255, 255, 0.07)
                    },
                );
                let wgt = if name == "b" {
                    Weight::Bold
                } else {
                    Weight::Regular
                };
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    font(13.0, wgt),
                    style::TEXT,
                );
                widgets::probe(ui, || format!("hsv:style:{name}"), r, Some(wrapped));
                if resp.clicked() {
                    style = Some((
                        name,
                        if wrapped {
                            StyleValue::None
                        } else {
                            StyleValue::On
                        },
                    ));
                }
                sx += 32.0;
            }
            let at = flow.place(40.0);
            let cr = Rect::from_min_size(pos2(at.x, at.y + 1.0), vec2(40.0, 24.0));
            let mut rgb = [255u8; 3];
            let picked = widgets::colour_input(ui, cr, &mut rgb);
            widgets::probe(ui, || "hsv:style:color".into(), cr, None);
            if picked {
                style = Some((
                    "color",
                    StyleValue::Str(format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])),
                ));
            }
            let nw = text_width(ui, "no color", &font(12.0, Weight::Regular)) + 16.0;
            let at = flow.place(nw);
            let nr = Rect::from_min_size(at, vec2(nw, 26.0));
            if widgets::activated(&pill(
                ui,
                nr,
                Id::unique(("hsv-nocolor", key)),
                "no color",
                false,
                12.0,
            )) {
                style = Some(("color", StyleValue::None));
            }
            *y = flow.y + 32.0;
            if let (Some((name, value)), false) = (style, items.is_empty()) {
                let s = range_of(sel, items.len());
                let before = items.len();
                items = e::apply_style(&items, s[0], s[1], name, &value);
                let shift = (items.len() as isize - before as isize).signum();
                let ns = [
                    (s[0] as isize + shift).max(0) as usize,
                    (s[1] as isize + shift).max(0) as usize,
                ];
                sel = Some([
                    ns[0].min(items.len().saturating_sub(1)),
                    ns[1].min(items.len().saturating_sub(1)),
                ]);
                out = Some(e::serialize(&items, ctx));
            }
        }
        let pr = Rect::from_min_size(pos2(x, *y), vec2(w.min(320.0), 76.0));
        let shown = out.clone().unwrap_or_else(|| text.to_owned());
        let ctx2 = ui.ctx().clone();
        if let Some(p) = self.preview(&ctx2) {
            preview(p, ui.painter(), pr, &shown);
        }
        ui.painter()
            .rect_stroke(pr, 6.0, Stroke::new(1.0, style::BORDER), StrokeKind::Inside);
        widgets::probe(ui, || format!("hsv:textPreview:{key}"), pr, None);
        *y = pr.bottom() + 2.0;
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            caption,
            font(11.0, Weight::Regular),
            style::FAINT,
        );
        *y += 16.0;
        match sel {
            Some(s) => {
                self.sel.insert(key.to_owned(), (s, shown));
            }
            None => {
                self.sel.remove(key);
            }
        }
        out.filter(|t| t != text)
    }

    fn chain_link(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        italics: bool,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        let json = wk.json.clone();
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            "Chain links",
            font(13.0, Weight::Semibold),
            style::TEXT,
        );
        *y += 18.0;
        *y += hint(
            ui,
            pos2(x, *y),
            w,
            "Every link after a chain’s head (always 20 points)",
            style::FAINT,
        ) + 6.0;
        let d = json
            .get("chainLinkDisplay")
            .filter(|d| matches!(d, Json::Obj(_)))
            .cloned();
        let Some(d) = d else {
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                "Not set: HitScoreVisualizer shows an underlined 20 in white.",
                style::FAINT,
            ) + 4.0;
            if !ro && button(ui, icons, x, *y, None, "Set the link text", "setLink", true).1 {
                if let Some(wk) = &mut self.work {
                    set(
                        &mut wk.json,
                        "chainLinkDisplay",
                        Json::Obj(vec![
                            ("text".into(), Json::str("%s")),
                            ("color".into(), Json::Arr(vec![Json::Num(1.0); 4])),
                        ]),
                    );
                    *changed = true;
                }
            }
            *y += 40.0;
            return;
        };
        let mut rgb = rgb_bytes(hsv::read_color(d.get("color")));
        ui.painter().text(
            pos2(x, *y + 14.0),
            Align2::LEFT_CENTER,
            "Color",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let cr = Rect::from_min_size(pos2(x + 50.0, *y + 2.0), vec2(40.0, 24.0));
        if !ro && widgets::colour_input(ui, cr, &mut rgb) {
            if let Some(wk) = &mut self.work {
                if let Some(d) = child_mut(&mut wk.json, "chainLinkDisplay") {
                    write_color(d, rgb);
                }
                *changed = true;
            }
        }
        // The opacity goes on the next line in a narrow pane.
        let mut flow = Flow::new(x, x + w, *y, 14.0, 30.0);
        let _ = flow.place(90.0);
        let at = flow.place(152.0 + text_width(ui, "100%", &font(11.0, Weight::Regular)));
        self.opacity(
            ui,
            at,
            "chainLinkDisplay",
            0,
            Some("chainLinkDisplay"),
            &text_of(&d),
            ro,
            changed,
        );
        *y = flow.y + 34.0;
        let json2 = json.clone();
        let d2 = d.clone();
        let preview = move |p: &Preview, painter: &egui::Painter, r: Rect, text: &str| {
            let mut j = json2.clone();
            let mut dd = d2.clone();
            set(&mut dd, "text", Json::str(text));
            set(&mut j, "chainLinkDisplay", dd);
            if let Some(c) = hsv::load_config(&j).config {
                let (t, color) =
                    hsv::judge(&c, &e::sample_details(0.0, 0.0, 0.0, "chainLink", 0.12));
                p.draw_text(
                    painter,
                    r,
                    &t,
                    opaque(color),
                    &score_opts(italics),
                    300.0,
                    6.0,
                    Some(BG),
                );
            }
        };
        let ctx = e::ctx_for(&json);
        if let Some(t) = self.text_builder(
            ui,
            icons,
            y,
            x,
            w,
            "chainLink",
            &text_of(&d),
            ctx,
            "Its text",
            ro,
            &preview,
        ) {
            if let Some(wk) = &mut self.work {
                if let Some(d) = child_mut(&mut wk.json, "chainLinkDisplay") {
                    set(d, "text", Json::Str(t));
                }
                *changed = true;
            }
        }
        if !ro
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                "Use HitScoreVisualizer’s",
                "unsetLink",
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                remove(&mut wk.json, "chainLinkDisplay");
                *changed = true;
            }
        }
        *y += 40.0;
    }

    /// The time dependency number's scale and decimals.
    fn timing(&mut self, ui: &egui::Ui, y: &mut f32, x: f32, w: f32, changed: &mut bool) {
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        let json = wk.json.clone();
        *y += h4(ui, pos2(x, *y), "How the time dependency number shows");
        let prec = json
            .get("timeDependenceDecimalPrecision")
            .filter(|v| !matches!(v, Json::Null))
            .map_or(1.0, |v| e::to_number(Some(v)));
        let off = json
            .get("timeDependenceDecimalOffset")
            .filter(|v| !matches!(v, Json::Null))
            .map_or(2.0, |v| e::to_number(Some(v)));
        let mut flow = Flow::new(x, x + w, *y, 16.0, 32.0);
        let at = flow.place(126.0);
        ui.painter().text(
            pos2(at.x, at.y + 13.0),
            Align2::LEFT_CENTER,
            "Scale",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let scales: Vec<String> = (0..4).map(|v| format!("×{}", 10u32.pow(v))).collect();
        let r1 = Rect::from_min_size(pos2(at.x + 46.0, at.y), vec2(80.0, 26.0));
        let pick1 = dropdown(
            &mut self.open_select,
            ui,
            r1,
            "tdOffset",
            &scales,
            (0..4).position(|v| f64::from(v) == off),
            !ro,
        );
        let at = flow.place(126.0);
        ui.painter().text(
            pos2(at.x, at.y + 13.0),
            Align2::LEFT_CENTER,
            "Decimals",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let decimals: Vec<String> = (0..5).map(|v| v.to_string()).collect();
        let r2 = Rect::from_min_size(pos2(at.x + 66.0, at.y), vec2(60.0, 26.0));
        let pick2 = dropdown(
            &mut self.open_select,
            ui,
            r2,
            "tdPrecision",
            &decimals,
            (0..5).position(|v| f64::from(v) == prec),
            !ro,
        );
        *y = flow.y + 32.0;
        if let Some(wk) = &mut self.work {
            if let Some(k) = pick1 {
                set(
                    &mut wk.json,
                    "timeDependenceDecimalOffset",
                    Json::Num(k as f64),
                );
                *changed = true;
            }
            if let Some(k) = pick2 {
                set(
                    &mut wk.json,
                    "timeDependenceDecimalPrecision",
                    Json::Num(k as f64),
                );
                *changed = true;
            }
            let ex = format!(
                "A time dependency of 0.123 shows as {}",
                e::td_number(&wk.json, 0.123)
            );
            *y += hint(ui, pos2(x, *y), w, &ex, style::FAINT) + 10.0;
        }
    }

    /// The miss or bad-cut texts.
    #[allow(clippy::too_many_arguments)]
    fn displays(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &'static str,
        title: &str,
        random_key: &'static str,
        bad: bool,
        stats: Option<&crate::app::hsv_app::HsvStats>,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        let json = wk.json.clone();
        *y += h4(ui, pos2(x, *y), title);
        let list = json.get(key).and_then(Json::as_array).map(<[Json]>::to_vec);
        let count = stats.map(|s| if bad { s.bad + s.bombs } else { s.misses });
        let what = if bad { "X" } else { "MISS" };
        let t = format!(
            "{}{}",
            if list.as_ref().is_some_and(|l| !l.is_empty()) {
                format!("Your texts instead of the game’s {what}.")
            } else {
                format!("None: the game’s {what} shows.")
            },
            count.map_or(String::new(), |c| format!(" This replay has {c}."))
        );
        *y += hint(ui, pos2(x, *y), w, &t, style::FAINT) + 6.0;
        if list.as_ref().is_some_and(|l| l.len() > 1) {
            ui.painter().text(
                pos2(x, *y + 13.0),
                Align2::LEFT_CENTER,
                "Which text shows",
                font(13.0, Weight::Regular),
                style::TEXT,
            );
            let options = vec!["one at random".to_owned(), "each in turn".to_owned()];
            let random = json.get(random_key) != Some(&Json::Bool(false));
            let r = Rect::from_min_size(pos2(x + 130.0, *y), vec2(130.0, 26.0));
            if let Some(k) = dropdown(
                &mut self.open_select,
                ui,
                r,
                &format!("{key}:random"),
                &options,
                Some(usize::from(!random)),
                !ro,
            ) {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, random_key, Json::Bool(k == 0));
                    *changed = true;
                }
            }
            *y += 34.0;
        }
        for (i, d) in list.clone().unwrap_or_default().iter().enumerate() {
            let top = *y;
            *y += 6.0;
            let mut rgb = rgb_bytes(hsv::read_color(d.get("color")));
            ui.painter().text(
                pos2(x + 10.0, *y + 14.0),
                Align2::LEFT_CENTER,
                "Color",
                font(13.0, Weight::Regular),
                style::TEXT,
            );
            let cr = Rect::from_min_size(pos2(x + 56.0, *y + 2.0), vec2(40.0, 24.0));
            if !ro && widgets::colour_input(ui, cr, &mut rgb) {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        write_color(&mut a[i], rgb);
                    }
                    *changed = true;
                }
            }
            let mut flow = Flow::new(x + 10.0, x + w - 10.0, *y, 8.0, 32.0);
            let _ = flow.place(86.0);
            let at = flow.place(152.0 + text_width(ui, "100%", &font(11.0, Weight::Regular)));
            self.opacity(ui, at, key, i, None, &text_of(d), ro, changed);
            if bad {
                let options: Vec<String> = BAD_TYPES.iter().map(|t| t.1.to_owned()).collect();
                let cur = d
                    .get("type")
                    .filter(|t| t.truthy())
                    .map_or_else(|| "All".to_owned(), Json::to_js_string);
                let at = flow.place(124.0);
                let r = Rect::from_min_size(pos2(at.x, at.y + 1.0), vec2(124.0, 26.0));
                if let Some(k) = dropdown(
                    &mut self.open_select,
                    ui,
                    r,
                    &format!("{key}:{i}:type"),
                    &options,
                    BAD_TYPES.iter().position(|t| t.0 == cur),
                    !ro,
                ) {
                    if let Some(wk) = &mut self.work {
                        if let Some(a) = list_mut(&mut wk.json, key) {
                            set(&mut a[i], "type", Json::str(BAD_TYPES[k].0));
                        }
                        *changed = true;
                    }
                }
            }
            let at = if ro {
                pos2(0.0, 0.0)
            } else {
                flow.place(button_w(ui, "Remove", false))
            };
            if !ro
                && button(
                    ui,
                    icons,
                    at.x,
                    at.y,
                    None,
                    "Remove",
                    &format!("removeDisplay:{key}:{i}"),
                    true,
                )
                .1
            {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        a.remove(i);
                    }
                    *changed = true;
                }
                return;
            }
            *y = flow.y + 34.0;
            let color = opaque(hsv::read_color(d.get("color")));
            let preview = move |p: &Preview, painter: &egui::Painter, r: Rect, text: &str| {
                p.draw_text(
                    painter,
                    r,
                    text,
                    color,
                    &bsr_shell::hit_scores::hsv_text(),
                    140.0,
                    6.0,
                    Some(BG),
                )
            };
            if let Some(t) = self.text_builder(
                ui,
                icons,
                y,
                x + 10.0,
                w - 20.0,
                &format!("{key}:{i}"),
                &text_of(d),
                Ctx::Plain,
                "Its text",
                ro,
                &preview,
            ) {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        set(&mut a[i], "text", Json::Str(t));
                    }
                    *changed = true;
                }
            }
            *y += 4.0;
            ui.painter().rect_stroke(
                Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
                10.0,
                Stroke::new(1.0, style::BORDER),
                StrokeKind::Inside,
            );
            *y += 8.0;
        }
        if !ro
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                if bad {
                    "Add a bad cut text"
                } else {
                    "Add a miss text"
                },
                &format!("addDisplay:{key}"),
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                let mut l = list.unwrap_or_default();
                l.push(if bad {
                    Json::Obj(vec![
                        ("text".into(), Json::str("Bad cut")),
                        (
                            "color".into(),
                            Json::Arr(vec![
                                Json::Num(1.0),
                                Json::Num(0.3),
                                Json::Num(0.3),
                                Json::Num(1.0),
                            ]),
                        ),
                        ("type".into(), Json::str("All")),
                    ])
                } else {
                    Json::Obj(vec![
                        ("text".into(), Json::str("MISS")),
                        (
                            "color".into(),
                            Json::Arr(vec![
                                Json::Num(1.0),
                                Json::Num(0.3),
                                Json::Num(0.3),
                                Json::Num(1.0),
                            ]),
                        ),
                    ])
                });
                set(&mut wk.json, key, Json::Arr(l));
                *changed = true;
            }
        }
        *y += 44.0;
    }

    /// Fly / fly with the end moved / stay at a point, a side view, the sliders.
    fn position(&mut self, ui: &egui::Ui, y: &mut f32, x: f32, w: f32, changed: &mut bool) {
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        let json = wk.json.clone();
        let vec_of = |v: Option<&Json>| -> Option<[f64; 3]> {
            match v? {
                Json::Arr(a) => {
                    Some([0, 1, 2].map(|i| a.get(i).and_then(Json::as_f64).unwrap_or(0.0)))
                }
                o @ Json::Obj(_) => {
                    Some(["x", "y", "z"].map(|k| o.get(k).and_then(Json::as_f64).unwrap_or(0.0)))
                }
                _ => None,
            }
        };
        let mode = if json.get("fixedPosition").is_some_and(Json::truthy) {
            "fixed"
        } else if json.get("targetPositionOffset").is_some_and(Json::truthy) {
            "offset"
        } else {
            "fly"
        };
        *y += h4(ui, pos2(x, *y), "Where the hit scores go");
        let modes = [
            (
                "fly",
                "Fly away",
                "From the cut along its lane, as in the game",
            ),
            (
                "offset",
                "Fly, end moved",
                "As in the game, the end point moved by the amounts below",
            ),
            (
                "fixed",
                "Stay at one point",
                "Every hit score shows and stays at the point below",
            ),
        ];
        let cards: Vec<(String, &str, &str, bool)> = modes
            .iter()
            .map(|(m, name, desc)| (format!("pos:{m}"), *name, *desc, mode == *m))
            .collect();
        let pick = self
            .mode_grid(ui, x, y, w, &cards, false, !ro)
            .0
            .map(|k| modes[k].0);
        *y += 3.0;
        let obj = |v: [f64; 3]| {
            Json::Obj(vec![
                ("x".into(), Json::Num(v[0])),
                ("y".into(), Json::Num(v[1])),
                ("z".into(), Json::Num(v[2])),
            ])
        };
        if let (Some(m), Some(wk)) = (pick, &mut self.work) {
            if m == "fixed" {
                let v = vec_of(wk.json.get("fixedPosition")).unwrap_or([0.0, 1.6, 4.0]);
                set(&mut wk.json, "fixedPosition", obj(v));
            } else {
                remove(&mut wk.json, "fixedPosition");
            }
            if m == "offset" {
                let v = vec_of(wk.json.get("targetPositionOffset")).unwrap_or([0.0, 0.5, 0.0]);
                set(&mut wk.json, "targetPositionOffset", obj(v));
            } else if m == "fly" {
                remove(&mut wk.json, "targetPositionOffset");
            }
            *changed = true;
            return;
        }
        let key = match mode {
            "fixed" => Some("fixedPosition"),
            "offset" => Some("targetPositionOffset"),
            _ => None,
        };
        let v = key.and_then(|k| vec_of(json.get(k)));
        // The side view: z to the right, y up.
        let d = Rect::from_min_size(pos2(x, *y), vec2(w, 130.0));
        let sx = d.width() / 380.0;
        let px = |z: f64| d.left() + ((22.0 + (z + 1.0) * 19.0) as f32) * sx;
        let py = |yy: f64| d.top() + (112.0 - yy * 28.0) as f32;
        let p = ui.painter();
        p.line_segment(
            [pos2(d.left(), py(0.0)), pos2(d.right(), py(0.0))],
            Stroke::new(1.0, Color32::from_gray(0x66)),
        );
        p.text(
            pos2(d.left() + 4.0, py(0.0) + 2.0),
            Align2::LEFT_TOP,
            "floor",
            font(10.0, Weight::Regular),
            Color32::from_gray(0x88),
        );
        p.circle_filled(pos2(px(0.0), py(1.7)), 6.0, Color32::from_gray(0xbb));
        p.line_segment(
            [pos2(px(0.0), py(1.6)), pos2(px(0.0), py(0.0))],
            Stroke::new(2.0, Color32::from_gray(0xbb)),
        );
        p.text(
            pos2(px(0.0) - 16.0, py(1.7) - 10.0),
            Align2::LEFT_BOTTOM,
            "player",
            font(10.0, Weight::Regular),
            Color32::from_gray(0xaa),
        );
        p.rect_filled(
            Rect::from_center_size(pos2(px(0.8), py(1.1)), vec2(8.0, 8.0)),
            0.0,
            Color32::from_rgb(0xe8, 0x31, 0x7d),
        );
        p.text(
            pos2(px(0.8) + 7.0, py(1.1) + 4.0),
            Align2::LEFT_TOP,
            "cut",
            font(10.0, Weight::Regular),
            Color32::from_gray(0xaa),
        );
        let gold = Color32::from_rgb(0xff, 0xd3, 0x4d);
        if let (Some(v), "fixed") = (v, mode) {
            p.circle_filled(pos2(px(v[2]), py(v[1])), 6.0, gold);
            p.text(
                pos2(px(v[2]) + 9.0, py(v[1]) - 6.0),
                Align2::LEFT_BOTTOM,
                "stays here",
                font(10.0, Weight::Regular),
                gold,
            );
        } else {
            let mut to = (0.15, 7.55);
            if let (Some(v), "offset") = (v, mode) {
                to = (to.0 + v[1], to.1 + v[2]);
            }
            p.extend(egui::Shape::dashed_line(
                &[pos2(px(0.8), py(1.1)), pos2(px(to.1), py(to.0))],
                Stroke::new(1.0, gold),
                4.0,
                3.0,
            ));
            p.circle_filled(pos2(px(to.1), py(to.0)), 5.0, gold);
            p.text(
                pos2(px(to.1) - 34.0, py(to.0) - 9.0),
                Align2::LEFT_BOTTOM,
                "ends here",
                font(10.0, Weight::Regular),
                gold,
            );
        }
        widgets::probe(ui, || "hsv:diagram".into(), d, None);
        *y += 136.0;
        if let (Some(k), Some(v)) = (key, v) {
            let ranges = [(-4.0, 4.0), (-1.0, 5.0), (-2.0, 16.0)];
            let labels = ["Left / right (x)", "Down / up (y)", "Near / far (z)"];
            for a in 0..3 {
                let r = Rect::from_min_size(pos2(x, *y), vec2(w, 34.0));
                let (_, sw) = widgets::range_row(ui, r, labels[a]);
                ui.painter().text(
                    pos2(r.right() - 10.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    bsr_shell::json::js_to_fixed(v[a], 2),
                    font(12.0, Weight::Regular),
                    style::DIM,
                );
                let sr = Rect::from_min_size(
                    pos2(r.right() - 10.0 - 42.0 - 12.0 - sw, r.center().y - 12.0),
                    vec2(sw, 24.0),
                );
                widgets::probe(ui, || format!("hsv:pos:{}", ["x", "y", "z"][a]), sr, None);
                if let (Some(nv), false) = (
                    range(
                        ui,
                        sr,
                        Id::unique(("hsv-pos", a)),
                        v[a],
                        ranges[a].0,
                        ranges[a].1,
                        0.05,
                    ),
                    ro,
                ) {
                    if let Some(wk) = &mut self.work {
                        let mut nvv = v;
                        nvv[a] = nv;
                        set(&mut wk.json, k, obj(nvv));
                        *changed = true;
                    }
                }
                *y += 36.0;
            }
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                if mode == "fixed" {
                    "In metres from the middle of the play area at the floor: y is the height, z how far ahead."
                } else {
                    "In metres, added to where the game’s scores end."
                },
                style::FAINT,
            ) + 8.0;
        }
    }

    /// The Advanced tab's number field: on Enter / leaving it, the text as read by e::adv_number (empty: `def`; an integer
    /// field truncated).
    #[allow(clippy::too_many_arguments)]
    fn adv_num(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        key: &str,
        value: f64,
        int: bool,
        def: f64,
        enabled: bool,
    ) -> Option<f64> {
        let id = Id::unique(("hsv-adv-num", key));
        let focused = ui.memory(|m| m.has_focus(id));
        let shown = if value.is_finite() {
            bsr_shell::json::js_number(value)
        } else {
            String::new()
        };
        let mut text = if focused {
            self.nums.get(key).cloned().unwrap_or_else(|| shown.clone())
        } else {
            shown
        };
        let resp = field(ui, r, &mut text, id, enabled);
        widgets::probe(ui, || format!("hsv:num:{key}"), r, None);
        self.nums.insert(key.to_owned(), text.clone());
        if resp.lost_focus() {
            self.nums.remove(key);
            let v = e::adv_number(&text, int, def);
            if v.to_bits() != value.to_bits() {
                return Some(v);
            }
        }
        None
    }

    /// The Advanced tab's field-by-field form of every HitScoreVisualizer field; "in the config" for the lists HSV may
    /// leave out.
    fn advanced_form(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        changed: &mut bool,
    ) {
        use e::AdvKind;
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        let mut json = wk.json.clone();
        let before = json.clone();
        let lf = font(13.0, Weight::Regular);
        let cx = x + 150.0;
        let row = |ui: &egui::Ui, y: &mut f32, label: &str, tip: &str| -> Rect {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
            ui.painter().text(
                pos2(x, r.center().y),
                Align2::LEFT_CENTER,
                label,
                lf.clone(),
                style::TEXT,
            );
            if !tip.is_empty() {
                let _ = ui
                    .interact(
                        Rect::from_min_size(r.min, vec2(140.0, 32.0)),
                        Id::unique(("hsv-adv-tip", label)),
                        Sense::hover(),
                    )
                    .on_hover_text(tip);
            }
            *y += 34.0;
            r
        };
        let r = row(ui, y, "Display mode", "Format: the judgment text with its tokens (%b %c %a %t %B %C %A %T %d %s %p %% %n); TextOnly: the text as is; Numeric: the score; ScoreOnTop / None: the score above / below the text; Directions: the text and the off-center arrow");
        let modes: Vec<String> = e::DISPLAY_MODES.iter().map(|m| (*m).to_owned()).collect();
        if let Some(i) = dropdown(
            &mut self.open_select,
            ui,
            Rect::from_min_size(pos2(cx, r.center().y - 13.0), vec2(150.0, 26.0)),
            "adv-displayMode",
            &modes,
            e::adv_display_mode(&json),
            !ro,
        ) {
            set(&mut json, "displayMode", Json::str(e::DISPLAY_MODES[i]));
        }
        for (key, label, def, tip) in [
            (
                "doIntermediateUpdates",
                "Intermediate updates",
                true,
                "Update the text while the after-cut swing is rated",
            ),
            (
                "assumeMaxPostSwing",
                "Assume max post swing",
                false,
                "The first text counts the after-cut part as its maximum",
            ),
        ] {
            let r = row(ui, y, label, tip);
            let on = json.get(key).and_then(Json::as_bool).unwrap_or(def);
            let sr = Rect::from_min_size(pos2(cx, r.center().y - 11.0), vec2(38.0, 22.0));
            let sw = switch(ui, sr, Id::unique(("hsv-adv-switch", key)), on);
            widgets::probe(ui, || format!("hsv:adv:{key}"), sr, Some(on));
            let keys = super::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
            if !ro && (sw.clicked() || keys.space()) {
                set(&mut json, key, Json::Bool(!on));
            }
        }
        for (key, label, tip) in [
            (
                "fixedPosition",
                "Fixed position",
                "The texts appear and stay here (x, y, z)",
            ),
            (
                "targetPositionOffset",
                "Target offset",
                "Added to where the texts fly (ignored with a fixed position)",
            ),
        ] {
            let r = row(ui, y, label, tip);
            let v = e::adv_vector(&json, key);
            let sr = Rect::from_min_size(pos2(cx, r.center().y - 11.0), vec2(38.0, 22.0));
            let sw = switch(ui, sr, Id::unique(("hsv-adv-vec", key)), v.is_some());
            widgets::probe(ui, || format!("hsv:adv:{key}"), sr, Some(v.is_some()));
            let keys = super::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
            if !ro && (sw.clicked() || keys.space()) {
                e::adv_vector_toggle(&mut json, key, v.is_none());
            }
            if let Some(v) = v {
                for (i, axis) in ["x", "y", "z"].iter().enumerate() {
                    let nr = Rect::from_min_size(
                        pos2(cx + 48.0 + i as f32 * 62.0, r.center().y - 13.0),
                        vec2(56.0, 26.0),
                    );
                    if let Some(n) =
                        self.adv_num(ui, nr, &format!("{key}.{axis}"), v[i], false, 0.0, !ro)
                    {
                        e::adv_vector_set(&mut json, key, i, if n.is_nan() { 0.0 } else { n });
                    }
                }
            }
        }
        for (key, label, def, tip) in [
            (
                "timeDependenceDecimalPrecision",
                "Time dependence decimals",
                1.0,
                "%t: digits after the point (0 to 99)",
            ),
            (
                "timeDependenceDecimalOffset",
                "Time dependence ×10^",
                2.0,
                "%t: the power of 10 it is multiplied by (0 to 38)",
            ),
        ] {
            let r = row(ui, y, label, tip);
            let cur = json.get(key).map_or(def, |v| e::to_number(Some(v)));
            if let Some(n) = self.adv_num(
                ui,
                Rect::from_min_size(pos2(cx, r.center().y - 13.0), vec2(64.0, 26.0)),
                key,
                cur,
                true,
                def,
                !ro,
            ) {
                set(&mut json, key, Json::Num(n));
            }
        }
        // The lists, with the chain link display and the random switches at their places.
        for (key, label, kind, nullable) in e::ADV_LISTS {
            if key == "beforeCutAngleJudgments" {
                self.adv_chain_link(ui, y, x, w, &mut json, ro);
            }
            if let Some((rk, rl)) = match key {
                "badCutDisplays" => Some(("randomizeBadCutDisplays", "Random bad cut texts")),
                "missDisplays" => Some(("randomizeMissDisplays", "Random miss texts")),
                _ => None,
            } {
                let r = row(ui, y, rl, "Pick at random (else in turn)");
                let on = json.get(rk).and_then(Json::as_bool).unwrap_or(true);
                let sr = Rect::from_min_size(pos2(cx, r.center().y - 11.0), vec2(38.0, 22.0));
                let sw = switch(ui, sr, Id::unique(("hsv-adv-switch", rk)), on);
                widgets::probe(ui, || format!("hsv:adv:{rk}"), sr, Some(on));
                let keys = super::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
                if !ro && (sw.clicked() || keys.space()) {
                    set(&mut json, rk, Json::Bool(!on));
                }
            }
            let top = *y;
            *y += 6.0;
            ui.painter().text(
                pos2(x + 10.0, *y + 11.0),
                Align2::LEFT_CENTER,
                label,
                font(12.5, Weight::Semibold),
                style::TEXT,
            );
            let on = json.get(key).is_some_and(|v| matches!(v, Json::Arr(_)));
            if nullable {
                let er = Rect::from_min_size(pos2(x + w - 10.0 - 130.0, *y), vec2(130.0, 22.0));
                let sr = Rect::from_min_size(pos2(er.left(), er.top()), vec2(38.0, 22.0));
                let sw = switch(ui, sr, Id::unique(("hsv-adv-enable", key)), on)
                    .on_hover_text("Leave out of the config");
                ui.painter().text(
                    pos2(sr.right() + 6.0, sr.center().y),
                    Align2::LEFT_CENTER,
                    "in the config",
                    font(12.0, Weight::Regular),
                    style::DIM,
                );
                widgets::probe(ui, || format!("hsv:adv:enable:{key}"), sr, Some(on));
                let keys = super::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
                if !ro && (sw.clicked() || keys.space()) {
                    e::adv_list_enable(&mut json, key, !on);
                }
            }
            *y += 28.0;
            if on {
                let items = json
                    .get(key)
                    .and_then(Json::as_array)
                    .map(<[Json]>::to_vec)
                    .unwrap_or_default();
                for (i, item) in items.iter().enumerate() {
                    let mut it = item.clone();
                    let mut flow = Flow::new(x + 10.0, x + w - 10.0, *y, 6.0, 32.0);
                    let id = format!("{key}.{i}");
                    if matches!(kind, AdvKind::Judgment | AdvKind::Segment { .. }) {
                        let at = flow.place(36.0 + 64.0);
                        ui.painter().text(
                            pos2(at.x, at.y + 13.0),
                            Align2::LEFT_CENTER,
                            "from",
                            font(12.0, Weight::Regular),
                            style::DIM,
                        );
                        let cur = it.get("threshold").map_or(0.0, |v| e::to_number(Some(v)));
                        let float = matches!(kind, AdvKind::Segment { float: true });
                        if let Some(n) = self.adv_num(
                            ui,
                            Rect::from_min_size(pos2(at.x + 36.0, at.y), vec2(64.0, 26.0)),
                            &format!("{id}.threshold"),
                            cur,
                            !float,
                            0.0,
                            !ro,
                        ) {
                            set(&mut it, "threshold", Json::Num(n));
                        }
                    }
                    let at = flow.place(180.0);
                    let mut text = text_of(&it);
                    let tr = Rect::from_min_size(at, vec2(180.0, 26.0));
                    if field(
                        ui,
                        tr,
                        &mut text,
                        Id::unique(("hsv-adv-text", id.as_str())),
                        !ro,
                    )
                    .changed()
                    {
                        set(&mut it, "text", Json::Str(text));
                    }
                    widgets::probe(ui, || format!("hsv:text:{id}"), tr, None);
                    if matches!(kind, AdvKind::Judgment | AdvKind::Display { .. }) {
                        let at = flow.place(44.0 + 6.0 + 52.0);
                        let c = it
                            .get("color")
                            .and_then(Json::as_array)
                            .map(|a| {
                                a.iter()
                                    .map(|v| e::to_number(Some(v)))
                                    .collect::<Vec<f64>>()
                            })
                            .unwrap_or_else(|| vec![1.0; 4]);
                        let hex = e::to_hex(&c);
                        let byte =
                            |j: usize| u8::from_str_radix(&hex[1 + j..3 + j], 16).unwrap_or(0);
                        let mut rgb = [byte(0), byte(2), byte(4)];
                        let cr = Rect::from_min_size(at, vec2(44.0, 26.0));
                        let picked = if ro {
                            ui.painter().rect_filled(
                                cr.shrink2(vec2(4.0, 2.0)),
                                4.0,
                                Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                            );
                            false
                        } else {
                            widgets::colour_input(ui, cr, &mut rgb)
                        };
                        if picked {
                            e::adv_color_rgb(
                                &mut it,
                                &format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                            );
                        }
                        let alpha = c.get(3).copied().unwrap_or(1.0);
                        if let Some(n) = self.adv_num(
                            ui,
                            Rect::from_min_size(pos2(at.x + 50.0, at.y), vec2(52.0, 26.0)),
                            &format!("{id}.alpha"),
                            alpha,
                            false,
                            0.0,
                            !ro,
                        ) {
                            e::adv_color_alpha(&mut it, &bsr_shell::json::js_number(n));
                        }
                    }
                    if kind == AdvKind::Judgment {
                        let at = flow.place(38.0 + 6.0 + 30.0);
                        let on = it.get("fade").is_some_and(Json::truthy);
                        let sr = Rect::from_min_size(pos2(at.x, at.y + 2.0), vec2(38.0, 22.0));
                        let sw = switch(ui, sr, Id::unique(("hsv-adv-fade", id.as_str())), on)
                            .on_hover_text("Fade toward the next higher judgment's color");
                        ui.painter().text(
                            pos2(sr.right() + 6.0, sr.center().y),
                            Align2::LEFT_CENTER,
                            "fade",
                            font(12.0, Weight::Regular),
                            style::DIM,
                        );
                        let keys =
                            super::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
                        if !ro && (sw.clicked() || keys.space()) {
                            set(&mut it, "fade", Json::Bool(!on));
                        }
                    }
                    if kind == (AdvKind::Display { bad: true }) {
                        let at = flow.place(150.0);
                        let names: Vec<String> = BAD_TYPES.iter().map(|t| t.1.to_owned()).collect();
                        let cur = it
                            .get("type")
                            .map_or_else(|| "All".to_owned(), Json::to_js_string);
                        let ci = BAD_TYPES.iter().position(|t| t.0 == cur);
                        if let Some(k) = dropdown(
                            &mut self.open_select,
                            ui,
                            Rect::from_min_size(at, vec2(150.0, 26.0)),
                            &format!("adv-type-{id}"),
                            &names,
                            ci,
                            !ro,
                        ) {
                            set(&mut it, "type", Json::str(BAD_TYPES[k].0));
                        }
                    }
                    let mut act = None;
                    if !ro {
                        let at = flow.place(28.0 * 2.0 + 4.0);
                        for (k, (icon, tip)) in [("arrow-up", "Up"), ("trash-can", "Remove")]
                            .iter()
                            .enumerate()
                        {
                            let br = Rect::from_min_size(
                                pos2(at.x + k as f32 * 32.0, at.y),
                                vec2(28.0, 26.0),
                            );
                            let enabled = !(k == 0 && i == 0);
                            let resp = ui
                                .interact(
                                    br,
                                    Id::unique(("hsv-adv-row", id.as_str(), k)),
                                    Sense::CLICK,
                                )
                                .on_hover_text(*tip);
                            ui.painter().rect_filled(
                                br,
                                7.0,
                                if resp.hovered() && enabled {
                                    rgba(255, 255, 255, 0.14)
                                } else {
                                    rgba(255, 255, 255, 0.06)
                                },
                            );
                            icons.paint(
                                ui,
                                icon,
                                Rect::from_center_size(br.center(), vec2(13.0, 13.0)),
                                if enabled { style::TEXT } else { style::FAINT },
                            );
                            widgets::probe(
                                ui,
                                || format!("hsv:adv:{}:{id}", if k == 0 { "up" } else { "remove" }),
                                br,
                                None,
                            );
                            let keys = super::focus::item(ui, resp.id, br, 7.0, resp.clicked());
                            if enabled && (resp.clicked() || keys.activate()) {
                                act = Some(k);
                            }
                        }
                    }
                    if it != *item {
                        if let Some(a) = child_mut(&mut json, key).and_then(|l| {
                            if let Json::Arr(a) = l {
                                a.get_mut(i)
                            } else {
                                None
                            }
                        }) {
                            *a = it;
                        }
                    }
                    match act {
                        Some(0) => e::adv_list_up(&mut json, key, i),
                        Some(_) => e::adv_list_remove(&mut json, key, i),
                        None => {}
                    }
                    *y = flow.y + 32.0;
                }
                if !ro {
                    let (_, add) = button(
                        ui,
                        icons,
                        x + 10.0,
                        *y,
                        Some("plus"),
                        "Add",
                        &format!("adv-add-{key}"),
                        true,
                    );
                    if add {
                        e::adv_list_add(&mut json, key, kind);
                    }
                    *y += 36.0;
                }
            }
            *y += 4.0;
            ui.painter().rect_stroke(
                Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
                10.0,
                Stroke::new(1.0, style::BORDER),
                StrokeKind::Inside,
            );
            *y += 8.0;
        }
        if json != before {
            if let Some(wk) = &mut self.work {
                wk.json = json;
                *changed = true;
            }
        }
    }

    /// The Advanced tab's chain link display: an object or none ("in the config"), its text and colour.
    fn adv_chain_link(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        json: &mut Json,
        ro: bool,
    ) {
        let top = *y;
        *y += 6.0;
        ui.painter().text(
            pos2(x + 10.0, *y + 11.0),
            Align2::LEFT_CENTER,
            "Chain link display",
            font(12.5, Weight::Semibold),
            style::TEXT,
        );
        let on = json.get("chainLinkDisplay").is_some_and(Json::truthy);
        let sr = Rect::from_min_size(pos2(x + w - 10.0 - 130.0, *y), vec2(38.0, 22.0));
        let sw = switch(ui, sr, Id::unique("hsv-adv-enable-link"), on);
        ui.painter().text(
            pos2(sr.right() + 6.0, sr.center().y),
            Align2::LEFT_CENTER,
            "in the config",
            font(12.0, Weight::Regular),
            style::DIM,
        );
        widgets::probe(
            ui,
            || "hsv:adv:enable:chainLinkDisplay".into(),
            sr,
            Some(on),
        );
        let keys = super::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
        if !ro && (sw.clicked() || keys.space()) {
            if on {
                remove(json, "chainLinkDisplay");
            } else {
                set(json, "chainLinkDisplay", e::adv_chain_link_new());
            }
        }
        *y += 28.0;
        if on {
            if let Some(link) = child_mut(json, "chainLinkDisplay") {
                let mut text = text_of(link);
                let tr = Rect::from_min_size(pos2(x + 10.0, *y), vec2(180.0, 26.0));
                if field(ui, tr, &mut text, Id::unique("hsv-adv-link-text"), !ro).changed() {
                    set(link, "text", Json::Str(text));
                }
                let c = link
                    .get("color")
                    .and_then(Json::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|v| e::to_number(Some(v)))
                            .collect::<Vec<f64>>()
                    })
                    .unwrap_or_else(|| vec![1.0; 4]);
                let hex = e::to_hex(&c);
                let byte = |j: usize| u8::from_str_radix(&hex[1 + j..3 + j], 16).unwrap_or(0);
                let mut rgb = [byte(0), byte(2), byte(4)];
                let cr = Rect::from_min_size(pos2(tr.right() + 6.0, *y), vec2(44.0, 26.0));
                if !ro && widgets::colour_input(ui, cr, &mut rgb) {
                    e::adv_color_rgb(
                        link,
                        &format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                    );
                }
                let alpha = c.get(3).copied().unwrap_or(1.0);
                if let Some(n) = self.adv_num(
                    ui,
                    Rect::from_min_size(pos2(cr.right() + 6.0, *y), vec2(52.0, 26.0)),
                    "chainLinkDisplay.alpha",
                    alpha,
                    false,
                    0.0,
                    !ro,
                ) {
                    if let Some(link) = child_mut(json, "chainLinkDisplay") {
                        e::adv_color_alpha(link, &bsr_shell::json::js_number(n));
                    }
                }
                *y += 34.0;
            }
        }
        *y += 4.0;
        ui.painter().rect_stroke(
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
            10.0,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        *y += 8.0;
    }

    /// The Advanced tab: the version, HSV's own state, every field, the sample judgments, the JSON itself.
    #[allow(clippy::too_many_arguments)]
    fn advanced(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        changed: &mut bool,
        actions: &mut Vec<Action>,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.ro;
        let json = wk.json.clone();
        *y += hint(ui, pos2(x, *y), w, "HitScoreVisualizer's version and own checks, sample judgments, and the JSON itself (every field, and anything the tabs do not show).", style::FAINT) + 8.0;
        ui.painter().text(
            pos2(x, *y + 14.0),
            Align2::LEFT_CENTER,
            "Version",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let mut vx = x + 70.0;
        for k in ["majorVersion", "minorVersion", "patchVersion"] {
            let r = Rect::from_min_size(pos2(vx, *y), vec2(46.0, 28.0));
            let cur = json.get(k).and_then(Json::as_f64).unwrap_or(0.0);
            if let Some(v) = self.number(ui, r, &format!("version:{k}"), cur, !ro) {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, k, Json::Num(v.trunc()));
                    *changed = true;
                }
            }
            widgets::probe(ui, || format!("hsv:version:{k}"), r, None);
            vx += 52.0;
        }
        *y += 36.0;
        let r = hsv::load_config(&json);
        let state = if r.config.is_some() {
            hsv::state_description(r.state, r.config.as_ref())
        } else {
            format!(
                "{} {}",
                hsv::state_description(r.state, None),
                r.error.clone().unwrap_or_default()
            )
        };
        let c = if r.usable {
            style::DIM
        } else {
            Color32::from_rgb(0xff, 0x9a, 0x9a)
        };
        *y += hint(ui, pos2(x, *y), w, &state, c) + 2.0;
        for warn in &r.warnings {
            *y += hint(ui, pos2(x, *y), w, warn, c) + 2.0;
        }
        *y += 8.0;
        self.advanced_form(ui, icons, y, x, w, changed);
        *y += 8.0;
        if let Some(cfg) = &r.config {
            *y += h4(ui, pos2(x, *y), "Preview");
            for (g, b, c2, a, max, label) in [
                ("normal", 70.0, 15.0, 30.0, 115.0, "115"),
                ("normal", 70.0, 12.0, 28.0, 115.0, "110"),
                ("normal", 64.0, 10.0, 30.0, 115.0, "104"),
                ("normal", 50.0, 8.0, 20.0, 115.0, "78"),
                ("chainHead", 70.0, 15.0, 0.0, 85.0, "chain head 85"),
                ("chainLink", 0.0, 0.0, 0.0, 20.0, "chain link"),
            ] {
                let total = b + c2 + a + if g == "chainLink" { 20.0 } else { 0.0 };
                let d = hsv::Details {
                    gameplay: g,
                    before: b,
                    center: c2,
                    after: a,
                    total,
                    max,
                    cut_normal: [0.6, 0.6, 0.53],
                    note_position: [0.0, 1.0, 0.2],
                    cut_point: [0.05, 1.02, 0.2],
                };
                let (text, color) = hsv::judge(cfg, &d);
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(x, *y + 3.0), vec2(14.0, 14.0)),
                    3.0,
                    css(&color),
                );
                ui.painter().text(
                    pos2(x + 20.0, *y + 10.0),
                    Align2::LEFT_CENTER,
                    label,
                    font(12.0, Weight::Regular),
                    style::TEXT,
                );
                let mono = egui::FontId::monospace(11.0);
                let shown = widgets::ellipsize(
                    ui,
                    &Json::Str(text).stringify(),
                    &mono,
                    (w - 130.0).max(30.0),
                );
                ui.painter().text(
                    pos2(x + 120.0, *y + 10.0),
                    Align2::LEFT_CENTER,
                    shown,
                    mono,
                    style::DIM,
                );
                *y += 22.0;
            }
            *y += 8.0;
        }
        let hr = Rect::from_min_size(pos2(x, *y), vec2(w, 20.0));
        let resp = ui.interact(hr, Id::unique("hsv-raw-toggle"), Sense::CLICK);
        ui.painter().text(
            hr.left_center(),
            Align2::LEFT_CENTER,
            format!("{} JSON", if self.raw_open { "▾" } else { "▸" }),
            font(12.5, Weight::Semibold),
            style::TEXT,
        );
        widgets::probe(ui, || "hsv:jsonToggle".into(), hr, Some(self.raw_open));
        if resp.clicked() {
            self.raw_open = !self.raw_open;
        }
        *y += 24.0;
        if self.raw_open {
            if self.raw.as_ref().is_none_or(|(j, _)| *j != json) {
                self.raw = Some((json.clone(), json.stringify_pretty()));
            }
            let rr = Rect::from_min_size(pos2(x, *y), vec2(w, 220.0));
            let (_, text) = self.raw.as_mut().unwrap();
            let te = egui::TextEdit::multiline(text)
                .id(Id::unique("hsv-raw"))
                .font(egui::FontId::monospace(11.5))
                .interactive(!ro)
                .desired_rows(12);
            ui.put(rr, te);
            widgets::probe(ui, || "hsv:json".into(), rr, None);
            *y += 226.0;
            if !ro && button(ui, icons, x, *y, None, "Apply JSON", "applyJson", true).1 {
                let text = self.raw.as_ref().map(|r| r.1.clone()).unwrap_or_default();
                let r = hsv::load_config(&Json::Str(text.clone()));
                if r.config.is_none() && r.state == hsv::ConfigState::Broken {
                    actions.push(Action::HsvMessage {
                        text: format!("Not applied: {}", r.error.clone().unwrap_or_default()),
                        error: true,
                    });
                } else if let Some(wk) = &mut self.work {
                    let parsed = bsr_shell::json::parse(&text)
                        .ok()
                        .or_else(|| r.config.as_ref().map(hsv::write_config));
                    if let Some(p) = parsed {
                        wk.json = p;
                        *changed = true;
                    }
                }
            }
            *y += 40.0;
        }
    }
}
