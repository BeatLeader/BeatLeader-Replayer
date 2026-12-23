mod describe;
mod lists;

use egui::{pos2, vec2, Align2, Color32, FontId, Id, Rect, Sense, Stroke, StrokeKind};

use crate::platform::FileDialog;
use crate::ui::icons::Icon;
use crate::ui::links;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, bar_button, glass, hint, segmented, text_width};
use crate::ui::{Action, Ui, View};
use describe::{describe, open_hint};

const TABS: [&str; 2] = ["Replays", "Maps"];
const TITLE: &str = "BeatLeader Replayer";
const NARROW_MAX_W: f32 = 640.0;
const HEAD_TO_FIELD: f32 = 14.0;
const FIELD_H: f32 = 42.0;
const FIELD_TO_HINT: f32 = 10.0;
const ERROR_RED: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
const GEAR: f32 = 32.0;
const GEAR_GAP: f32 = 8.0;

struct OpenBoxLayout {
    w: f32,
    narrow: bool,
    pad_x: f32,
    pad_top: f32,
    pad_bottom: f32,
    title_font: FontId,
    version_font: FontId,
    version: String,
    tabs_w: f32,
    wrap_head: bool,
    title_y: f32,
    tabs_y: f32,
    head_h: f32,
    hint_space: f32,
}

impl OpenBoxLayout {
    /// The hint's height is from the text before this frame's typing: a change of its lines shows a frame later.
    fn new(ui: &egui::Ui, screen: Rect, hint_text: String) -> OpenBoxLayout {
        let w = 760f32.min(screen.width() - 2.0 * style::GUTTER);
        let narrow = screen.width() <= NARROW_MAX_W;
        let (pad_x, pad_top, pad_bottom) = if narrow {
            (12.0, 14.0, 10.0)
        } else {
            (18.0, 18.0, 14.0)
        };
        let title_font = font(if narrow { 17.0 } else { 20.0 }, Weight::Bold);
        let version_font = font(11.0, Weight::Regular);
        let version = crate::applog::version();
        let tabs_w = TABS
            .iter()
            .map(|l| text_width(ui, l, &font(13.0, Weight::Semibold)) + 24.0)
            .sum::<f32>()
            + 6.0;
        let icon_size = if narrow { 30.0 } else { 36.0 };
        let title_w = icon_size
            + 10.0
            + text_width(ui, TITLE, &title_font)
            + 8.0
            + text_width(ui, &version, &version_font);
        let wrap_head = title_w + 12.0 + tabs_w + GEAR_GAP + GEAR > w - 2.0 * pad_x;
        let (title_y, tabs_y, head_h) = if wrap_head {
            (13.0, 38.0, 74.0)
        } else {
            (17.0, 1.0, 34.0)
        };
        let hint_h = ui
            .painter()
            .layout(
                hint_text,
                font(11.0, Weight::Regular),
                style::DIM,
                w - 2.0 * pad_x,
            )
            .size()
            .y;
        OpenBoxLayout {
            w,
            narrow,
            pad_x,
            pad_top,
            pad_bottom,
            title_font,
            version_font,
            version,
            tabs_w,
            wrap_head,
            title_y,
            tabs_y,
            head_h,
            hint_space: 34f32.max(hint_h + 6.0),
        }
    }

    fn height(&self) -> f32 {
        self.pad_top
            + self.head_h
            + HEAD_TO_FIELD
            + FIELD_H
            + FIELD_TO_HINT
            + self.hint_space
            + self.pad_bottom
    }
}

fn box_top(ui: &egui::Ui, screen: Rect, layout: &OpenBoxLayout) -> f32 {
    let top = if layout.narrow {
        16.0
    } else {
        24f32.max(screen.height() * 0.08)
    };
    // The box rises when the on-screen keyboard would cover its field (a phone in landscape).
    let keyboard = crate::platform::keyboard_height();
    if keyboard > 0.0 {
        let field_bottom = layout.pad_top + layout.head_h + HEAD_TO_FIELD + FIELD_H + 8.0;
        top.min(
            (ui.ctx().viewport_rect().bottom() - keyboard - field_bottom - screen.top()).max(0.0),
        )
    } else {
        top
    }
}

impl Ui {
    pub(super) fn open_box_ui(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let ctx = ui.ctx().clone();
        self.open_backdrop(&ctx, view);
        self.popover = None;
        self.picker_open = false;
        let layout = OpenBoxLayout::new(
            ui,
            screen,
            open_hint(self.open_text.trim(), self.open_maps, self.open_error).0,
        );
        let top = box_top(ui, screen, &layout);
        let left = screen.center().x - layout.w / 2.0;
        let mut list_top = f32::NAN;
        egui::Area::new(Id::unique("open"))
            .fixed_pos(pos2(left, screen.top() + top))
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                list_top = self.open_card(ui, &layout, view, actions);
            });
        let card = view.assoc.ask && !view.has_load && self.open_box;
        let bottom = screen.bottom() - 16.0 - if card { links::CARD_H + 10.0 } else { 0.0 };
        if list_top.is_finite() && self.open_box {
            self.start_list(&ctx, left, list_top, layout.w, bottom, view, actions);
        }
        if card {
            let r = Rect::from_min_size(
                pos2(left, screen.bottom() - 16.0 - links::CARD_H),
                vec2(layout.w, links::CARD_H),
            );
            self.consent_card(&ctx, r, actions);
        }
    }

    fn open_backdrop(&mut self, ctx: &egui::Context, view: &View) {
        let full = ctx.viewport_rect();
        egui::Area::new(Id::unique("open-back"))
            .fixed_pos(full.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(full.size(), Sense::CLICK);
                if view.has_load {
                    ui.painter().rect_filled(rect, 0.0, rgba(5, 5, 10, 0.55));
                } else {
                    let painter = ui.painter().clone();
                    self.start_bg(&painter, rect, &view.env_bg);
                }
                if response.clicked() && view.has_load {
                    self.open_box = false;
                }
            });
    }

    fn open_card(
        &mut self,
        ui: &mut egui::Ui,
        layout: &OpenBoxLayout,
        view: &View,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let maps = self.open_maps;
        let (rect, _) = ui.allocate_exact_size(vec2(layout.w, layout.height()), Sense::CLICK);
        glass(ui, rect, style::RADIUS, style::PANEL);
        let inner = Rect::from_min_max(
            rect.min + vec2(layout.pad_x, layout.pad_top),
            rect.max - vec2(layout.pad_x, layout.pad_bottom),
        );
        self.open_head(ui, inner, layout);
        let fy = inner.top() + layout.head_h + HEAD_TO_FIELD;
        let folder = Rect::from_min_size(pos2(inner.right() - FIELD_H, fy), vec2(FIELD_H, FIELD_H));
        let open_font = font(13.0, Weight::Semibold);
        let ow = text_width(ui, "Open", &open_font) + if layout.narrow { 28.0 } else { 36.0 };
        let open = Rect::from_min_size(pos2(folder.left() - 8.0 - ow, fy), vec2(ow, FIELD_H));
        let field = Rect::from_min_max(
            pos2(inner.left(), fy),
            pos2(open.left() - 8.0, fy + FIELD_H),
        );
        let (focused, submit) = self.open_field(ui, field, maps);
        let open_response = ui.interact(open, Id::unique("open-button"), Sense::CLICK);
        widgets::probe(ui, || "field:open".into(), field, Some(focused));
        widgets::probe(ui, || "button:open".into(), open, None);
        paint_open_button(ui, open, &open_response, open_font);
        self.file_button(ui, folder, maps, view, actions);
        let text = self.open_text.trim().to_owned();
        let (hint_text, error) = open_hint(&text, maps, self.open_error);
        hint(
            ui,
            pos2(inner.left() + 2.0, fy + FIELD_H + FIELD_TO_HINT),
            inner.width(),
            &hint_text,
            if error { ERROR_RED } else { style::DIM },
        );
        let pressed = submit || open_response.clicked();
        if pressed && !text.is_empty() {
            match describe(&text, maps) {
                Ok(_) => {
                    actions.push(Action::Open {
                        text: text.clone(),
                        maps,
                    });
                    self.open_box = false;
                    self.open_error = false;
                }
                Err(_) => self.open_error = true,
            }
        } else if pressed {
            self.focus_field = true;
        }
        rect.bottom() + 14.0
    }

    fn open_head(&mut self, ui: &egui::Ui, inner: Rect, layout: &OpenBoxLayout) {
        let maps = self.open_maps;
        let icon_size = if layout.narrow { 30.0 } else { 36.0 };
        let icon_rect = Rect::from_center_size(
            pos2(inner.left() + icon_size * 0.5, inner.top() + layout.title_y),
            vec2(icon_size, icon_size),
        );
        if let Some(tex) = crate::ui::cards::svg_texture(ui.ctx(), "favicon", false) {
            ui.painter().image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let title = ui.painter().text(
            pos2(icon_rect.right() + 10.0, inner.top() + layout.title_y),
            Align2::LEFT_CENTER,
            TITLE,
            layout.title_font.clone(),
            style::TEXT,
        );
        ui.painter().text(
            pos2(title.right() + 8.0, title.bottom() - 3.0),
            Align2::LEFT_BOTTOM,
            &layout.version,
            layout.version_font.clone(),
            style::FAINT,
        );
        let tabs_x = if layout.wrap_head {
            inner.left()
        } else {
            inner.right() - GEAR - GEAR_GAP - layout.tabs_w
        };
        let (tabs_rect, clicked) = segmented(
            ui,
            pos2(tabs_x, inner.top() + layout.tabs_y),
            Id::unique("open-tabs"),
            &TABS,
            maps as usize,
            true,
            13.0,
        );
        widgets::probe(ui, || "openTabs".to_owned(), tabs_rect, Some(maps));
        if let Some(i) = clicked {
            self.open_maps = i == 1;
            self.open_error = false;
            self.focus_field = true;
        }
        let gear = Rect::from_min_size(
            pos2(inner.right() - GEAR, tabs_rect.center().y - GEAR / 2.0),
            vec2(GEAR, GEAR),
        );
        let open = self.settings_open;
        let response = bar_button(
            ui,
            &mut self.icons,
            gear,
            Id::unique("start-settings"),
            Icon::Gear,
            open,
        )
        .on_hover_text("Settings");
        self.places.panels.push(gear);
        widgets::probe(ui, || "button:startSettings".into(), gear, Some(open));
        if response.clicked() {
            self.settings_open = !open;
        }
    }

    fn open_field(&mut self, ui: &mut egui::Ui, field: Rect, maps: bool) -> (bool, bool) {
        let ctx = ui.ctx().clone();
        let edit_id = Id::unique("open-field");
        let focused = ctx.memory(|m| m.has_focus(edit_id));
        ui.painter().rect_filled(field, 12.0, rgba(0, 0, 0, 0.35));
        if focused {
            ui.painter().rect_stroke(
                field.expand(3.0),
                15.0,
                Stroke::new(3.0, rgba(232, 49, 125, 0.25)),
                StrokeKind::Inside,
            );
        }
        ui.painter().rect_stroke(
            field,
            12.0,
            Stroke::new(
                1.0,
                if focused {
                    style::ACCENT
                } else {
                    rgba(255, 255, 255, 0.14)
                },
            ),
            StrokeKind::Inside,
        );
        let placeholder = if maps {
            "bsr code, map page, zip link or folder"
        } else {
            "Score id or link"
        };
        let edit = egui::TextEdit::singleline(&mut self.open_text)
            .id(edit_id)
            .frame(egui::Frame::NONE)
            .font(font(15.0, Weight::Regular))
            .text_color(style::TEXT)
            .hint_text(
                egui::RichText::new(placeholder)
                    .color(style::FAINT)
                    .font(font(15.0, Weight::Regular)),
            )
            .desired_width(field.width() - 28.0)
            .align(Align2::LEFT_CENTER);
        let response = ui.put(field.shrink2(vec2(14.0, 0.0)), edit);
        // Not on iOS: the focus would raise the on-screen keyboard over half the start page.
        if self.focus_field && !crate::platform::TRAITS.on_screen_keyboard {
            response.request_focus();
        }
        self.focus_field = false;
        if response.changed() {
            self.open_error = false;
        }
        let submit = response.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        (focused, submit)
    }

    fn file_button(
        &mut self,
        ui: &egui::Ui,
        folder: Rect,
        maps: bool,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let tip = if maps {
            "Open a map .zip, or a map's folder (its Info.dat)"
        } else {
            "Open a file (.bsor, a map .zip, .bplist), or a map's folder (its Info.dat)"
        };
        let response = ui
            .interact(folder, Id::unique("open-folder"), Sense::CLICK)
            .on_hover_text(tip);
        ui.painter().rect_filled(
            folder,
            12.0,
            if response.hovered() {
                rgba(255, 255, 255, 0.12)
            } else {
                rgba(255, 255, 255, 0.06)
            },
        );
        ui.painter().rect_stroke(
            folder,
            12.0,
            Stroke::new(1.0, rgba(255, 255, 255, 0.14)),
            StrokeKind::Inside,
        );
        self.icons.paint(
            ui,
            Icon::FolderOpen,
            Rect::from_center_size(folder.center(), vec2(18.0, 18.0)),
            style::TEXT,
        );
        widgets::probe(ui, || "button:startFile".into(), folder, None);
        if response.clicked() {
            actions.push(Action::FileDialog(if maps {
                FileDialog::StartMaps
            } else {
                FileDialog::StartReplays
            }));
            self.file_open_serial = Some(view.serial);
        }
    }
}

fn paint_open_button(ui: &egui::Ui, open: Rect, response: &egui::Response, f: FontId) {
    let fill = if response.is_pointer_button_down_on() {
        style::ACCENT_PRESS
    } else if response.hovered() {
        style::ACCENT_HOVER
    } else {
        style::ACCENT
    };
    ui.painter().rect_filled(open, 12.0, fill);
    ui.painter().text(
        open.center(),
        Align2::CENTER_CENTER,
        "Open",
        f,
        Color32::WHITE,
    );
}
