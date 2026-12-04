mod chips;
mod picker;
mod popover;

use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke};

pub use popover::Popover;

use crate::ui::format::{beats_shown, format_beat, format_seconds};
use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, bar_button, ellipsize, play_button, round_to_step, text_width};
use crate::ui::{glass, settings::Tab, Action, Ui, View};

const SPEED_WHEEL_STEP: f64 = 0.05;
const AMBER: Color32 = Color32::from_rgb(0xff, 0xcf, 0x66);
const ROW_LIFT: f32 = 7.0;
const CHIPS_MIN_ROOM_FOR_BACK: f32 = 200.0;

struct BarRow {
    cy: f32,
    button: f32,
    narrow640: bool,
    narrow520: bool,
    narrow400: bool,
}

impl BarRow {
    fn new(screen: Rect, bar: Rect) -> BarRow {
        let narrow520 = screen.width() <= 520.0;
        BarRow {
            cy: bar.top() + style::TIMELINE_H + (style::BAR_ROW - ROW_LIFT) / 2.0,
            button: if narrow520 { 34.0 } else { 40.0 },
            narrow640: screen.width() <= 640.0,
            narrow520,
            narrow400: screen.width() <= 400.0,
        }
    }
}

fn paint_backdrop(ui: &egui::Ui, screen: Rect, bar: Rect) {
    let full = ui.ctx().viewport_rect();
    let back = Rect::from_min_max(
        pos2(full.left(), bar.top() - 1.0),
        pos2(
            full.right(),
            bar.bottom() + (full.bottom() - screen.bottom()).max(0.0),
        ),
    );
    glass::add(ui, back, 0.0, style::BAR);
    ui.painter().rect_filled(back, 0.0, style::BAR);
    ui.painter().hline(
        back.x_range(),
        bar.top() - 0.5,
        Stroke::new(1.0, style::BORDER),
    );
}

fn wheel_delta(ui: &egui::Ui) -> f32 {
    ui.ctx().input(|i| {
        i.events
            .iter()
            .map(|e| {
                if let egui::Event::MouseWheel { delta, .. } = e {
                    delta.y
                } else {
                    0.0
                }
            })
            .sum()
    })
}

fn volume_icon(master: f64) -> Icon {
    if master <= 0.001 {
        Icon::VolumeMute
    } else if master < 0.4 {
        Icon::VolumeDown
    } else {
        Icon::VolumeUp
    }
}

fn hidden_kind_label(kind: &str) -> String {
    if kind == "decor" {
        "decorative walls".to_owned()
    } else {
        kind.to_owned()
    }
}

impl Ui {
    pub(super) fn bar(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        fade: f32,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) -> [Rect; 2] {
        let top = screen.bottom() - style::BAR_H + (1.0 - fade) * (style::BAR_H + 4.0);
        let mut anchors = [Rect::NOTHING; 2];
        egui::Area::new(Id::unique("bar"))
            .fixed_pos(pos2(screen.left(), top))
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(fade);
                let (bar, _) =
                    ui.allocate_exact_size(vec2(screen.width(), style::BAR_H), Sense::hover());
                paint_backdrop(ui, screen, bar);
                let track = Rect::from_min_max(
                    pos2(bar.left() + style::GUTTER + 2.0, bar.top()),
                    pos2(
                        bar.right() - style::GUTTER - 2.0,
                        bar.top() + style::TIMELINE_H,
                    ),
                );
                self.seek_track(ui, track, bar, view, s, actions);
                let row = BarRow::new(screen, bar);
                let x = self.transport(ui, &row, bar.left() + style::GUTTER, view, actions);
                let x = time_text(ui, &row, x, view, s);
                let mut rx = bar.right() - style::GUTTER;
                self.window_buttons(ui, &row, &mut rx, view, actions);
                if row.narrow640 {
                    self.popover = None;
                } else {
                    let volume = self.volume_button(ui, &row, &mut rx, s);
                    let speed = self.speed_pill(ui, &row, &mut rx, view, actions);
                    anchors = [speed, volume];
                }
                if view.zen_pill || !view.hidden.is_empty() {
                    self.hidden_objects_pill(ui, &row, &mut rx, view);
                }
                self.chips_and_tools(ui, &row, x, rx, view, actions);
            });
        anchors
    }

    fn transport(
        &mut self,
        ui: &egui::Ui,
        row: &BarRow,
        mut x: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let (cy, size) = (row.cy, row.button);
        let steps = view.playlist.as_ref().map(|p| (p.can_prev, p.can_next));
        if let Some((can_prev, _)) = steps {
            let r = Rect::from_center_size(pos2(x + size / 2.0, cy), vec2(size, size));
            if bar_button(
                ui,
                &mut self.icons,
                r,
                Id::unique("bar-previous"),
                Icon::StepBackward,
                false,
            )
            .on_hover_text("Previous replay (Shift+P)")
            .clicked()
                && can_prev
            {
                actions.push(Action::PlaylistStep(-1));
            }
            widgets::probe(ui, || "button:barPrevious".to_owned(), r, Some(can_prev));
            x = r.right() + 4.0;
        }
        let play_size = if row.narrow520 { 38.0 } else { 44.0 };
        let play =
            Rect::from_center_size(pos2(x + play_size / 2.0, cy), vec2(play_size, play_size));
        if play_button(ui, play, Id::unique("play"), view.playing)
            .on_hover_text("Play / pause (space)")
            .clicked()
        {
            actions.push(Action::TogglePlay);
        }
        widgets::probe(ui, || "button:play".to_owned(), play, Some(view.playing));
        x = play.right() + 4.0 + 4.0;
        if let Some((_, can_next)) = steps {
            let r = Rect::from_center_size(pos2(x + size / 2.0 - 4.0, cy), vec2(size, size));
            if bar_button(
                ui,
                &mut self.icons,
                r,
                Id::unique("bar-next"),
                Icon::StepForward,
                false,
            )
            .on_hover_text("Next replay (Shift+N)")
            .clicked()
                && can_next
            {
                actions.push(Action::PlaylistStep(1));
            }
            widgets::probe(ui, || "button:barNext".to_owned(), r, Some(can_next));
            x = r.right() + 4.0 + 4.0;
        }
        x
    }

    #[allow(clippy::too_many_arguments)]
    fn right_button(
        &mut self,
        ui: &egui::Ui,
        row: &BarRow,
        rx: &mut f32,
        icon: Icon,
        id: &str,
        active: bool,
        tip: &str,
    ) -> (Rect, bool) {
        let size = row.button;
        let r = Rect::from_min_size(pos2(*rx - size, row.cy - size / 2.0), vec2(size, size));
        *rx -= size + 4.0;
        let resp =
            bar_button(ui, &mut self.icons, r, Id::unique(id), icon, active).on_hover_text(tip);
        widgets::probe(ui, || format!("button:{id}"), r, Some(active));
        (r, resp.clicked())
    }

    fn window_buttons(
        &mut self,
        ui: &egui::Ui,
        row: &BarRow,
        rx: &mut f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        // An iOS app is always the whole screen.
        if !crate::platform::TRAITS.window_is_whole_screen
            && self
                .right_button(
                    ui,
                    row,
                    rx,
                    if view.fullscreen {
                        Icon::Compress
                    } else {
                        Icon::Expand
                    },
                    "fullscreen",
                    false,
                    if view.fullscreen {
                        "Exit fullscreen (f)"
                    } else {
                        "Enter fullscreen (f)"
                    },
                )
                .1
        {
            actions.push(Action::Fullscreen);
        }
        if !row.narrow520
            && self
                .right_button(
                    ui,
                    row,
                    rx,
                    Icon::VrCardboard,
                    "pov",
                    view.pov,
                    "First person view (shift+f)",
                )
                .1
        {
            actions.push(Action::Pov(!view.pov));
        }
        let settings_open = self.settings_open;
        let (gear, gear_clicked) = self.right_button(
            ui,
            row,
            rx,
            Icon::Gear,
            "settings",
            settings_open,
            "Settings",
        );
        self.places.panels.push(gear);
        if gear_clicked {
            self.settings_open = !settings_open;
            self.popover = None;
            if self.settings_open && view.preview && !self.tab_chosen {
                self.tab = Tab::MapView;
            }
        }
    }

    fn volume_button(&mut self, ui: &egui::Ui, row: &BarRow, rx: &mut f32, s: &Settings) -> Rect {
        let master = bsr_shell_play::settings_apply::volume_levels(s).master;
        let (rect, clicked) = self.right_button(
            ui,
            row,
            rx,
            volume_icon(master),
            "volume",
            self.popover == Some(Popover::Volume),
            "Volume",
        );
        if clicked {
            self.popover = if self.popover == Some(Popover::Volume) {
                None
            } else {
                Some(Popover::Volume)
            };
        }
        rect
    }

    fn speed_pill(
        &mut self,
        ui: &egui::Ui,
        row: &BarRow,
        rx: &mut f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) -> Rect {
        let label_font = font(13.0, Weight::Semibold);
        let modifier = crate::app::speed::speed_modifier(view.speed);
        let label = modifier.map_or_else(
            || format!("{}x", round_to_step(view.speed, 0.0001)),
            |m| m.0.to_owned(),
        );
        let slowed = view
            .slowed
            .map(|s| format!(" → {}x", bsr_shell_core::number::js_number(s)));
        let slowed_font = font(11.0, Weight::Regular);
        let slowed_w = slowed
            .as_ref()
            .map_or(0.0, |s| text_width(ui, s, &slowed_font));
        let w = (text_width(ui, &label, &label_font) + slowed_w + 20.0).max(48.0);
        let speed_rect = Rect::from_min_size(pos2(*rx - w, row.cy - 20.0), vec2(w, 40.0));
        *rx -= w + 4.0;
        let open = self.popover == Some(Popover::Speed);
        let tip = format!(
            "Replay speed: {}{}x (- / +)",
            modifier.map_or(String::new(), |m| format!("{}, ", m.1)),
            round_to_step(view.speed, 0.0001)
        );
        let response = ui
            .interact(speed_rect, Id::unique("speed"), Sense::CLICK)
            .on_hover_text(tip);
        widgets::probe(ui, || "button:speed".to_owned(), speed_rect, Some(open));
        ui.painter().rect_filled(
            speed_rect,
            style::RADIUS_S,
            if open {
                rgba(232, 49, 125, 0.35)
            } else if response.hovered() {
                style::HOVER
            } else {
                Color32::TRANSPARENT
            },
        );
        let label_w = text_width(ui, &label, &label_font);
        let lx = speed_rect.center().x - (label_w + slowed_w) / 2.0;
        ui.painter().text(
            pos2(lx, speed_rect.center().y),
            Align2::LEFT_CENTER,
            &label,
            label_font,
            if open { Color32::WHITE } else { style::TEXT },
        );
        if let Some(s) = &slowed {
            ui.painter().text(
                pos2(lx + label_w, speed_rect.center().y + 1.0),
                Align2::LEFT_CENTER,
                s,
                slowed_font,
                AMBER,
            );
        }
        if response.clicked() {
            self.popover = if open { None } else { Some(Popover::Speed) };
        }
        if response.hovered() {
            let dy = wheel_delta(ui);
            if dy != 0.0 {
                actions.push(Action::Speed(
                    (view.speed
                        + if dy > 0.0 {
                            SPEED_WHEEL_STEP
                        } else {
                            -SPEED_WHEEL_STEP
                        })
                    .clamp(0.0, 2.0),
                ));
            }
        }
        speed_rect
    }

    fn hidden_objects_pill(&mut self, ui: &egui::Ui, row: &BarRow, rx: &mut f32, view: &View) {
        let list = if view.hidden.len() == bsr_shell_core::query::ObjectKind::ALL.len() {
            "All objects".to_owned()
        } else {
            view.hidden
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    if i == 0 {
                        let l = hidden_kind_label(n);
                        l[..1].to_uppercase() + &l[1..]
                    } else {
                        hidden_kind_label(n)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut parts = Vec::new();
        if view.zen_pill {
            parts.push("Zen Mode".to_owned());
        }
        if !view.hidden.is_empty() {
            parts.push(format!("{list} hidden"));
        }
        let text = parts.join(" · ");
        let names = view
            .hidden
            .iter()
            .map(|n| hidden_kind_label(n))
            .collect::<Vec<_>>()
            .join(", ");
        let title = format!(
            "{}{} Click to change.",
            if view.zen_pill {
                "The map preview plays in Zen Mode (Map view tab). "
            } else {
                ""
            },
            if view.hidden.is_empty() {
                String::new()
            } else {
                format!("Not drawn: {names} (Player tab, Objects; for this page only).")
            }
        );
        let f = font(13.0, Weight::Semibold);
        let (cy, size) = (row.cy, row.button);
        let w = if row.narrow640 {
            40.0
        } else {
            (10.0 + 16.0 + 6.0 + text_width(ui, &text, &f) + 10.0).clamp(48.0, 260.0)
        };
        let r = Rect::from_min_size(pos2(*rx - w, cy - size / 2.0), vec2(w, size));
        *rx -= w + 4.0;
        let resp = ui
            .interact(r, Id::unique("hidden-objects"), Sense::CLICK)
            .on_hover_text(title);
        widgets::probe(ui, || format!("button:hiddenObjects:{text}"), r, None);
        ui.painter().rect_filled(
            r,
            style::RADIUS_S,
            if resp.hovered() {
                style::HOVER
            } else {
                Color32::TRANSPARENT
            },
        );
        let icon_at = if row.narrow640 {
            r.center().x - 8.0
        } else {
            r.left() + 10.0
        };
        self.icons.paint(
            ui,
            Icon::EyeSlash,
            Rect::from_min_size(pos2(icon_at, r.center().y - 8.0), vec2(16.0, 16.0)),
            AMBER,
        );
        if !row.narrow640 {
            let room = r.right() - 10.0 - (r.left() + 32.0);
            ui.painter().text(
                pos2(r.left() + 32.0, r.center().y),
                Align2::LEFT_CENTER,
                ellipsize(ui, &text, &f, room),
                f,
                AMBER,
            );
        }
        if resp.clicked() {
            let objects = (!view.hidden.is_empty()).then_some("Objects");
            let tab = if view.zen_pill && view.hidden.is_empty() {
                Tab::MapView
            } else {
                Tab::Player
            };
            self.open_settings_at(tab, objects);
        }
        // Its click doesn't close the panel it opens.
        self.places.panels.push(r);
    }

    fn chips_and_tools(
        &mut self,
        ui: &mut egui::Ui,
        row: &BarRow,
        mut x: f32,
        rx: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let cy = row.cy;
        let tools = view
            .map_view
            .as_ref()
            .map_or(0.0, |_| self.map_view_tools_width(ui));
        if view.map_view.as_ref().is_some_and(|m| m.replay)
            && rx - 8.0 - x - tools > CHIPS_MIN_ROOM_FOR_BACK
        {
            x = self.back_chip(ui, x, cy, actions);
        }
        let room = rx - 8.0 - x - tools;
        let end = self.chips(ui, pos2(x, cy), room, view);
        if let Some(map_view) = &view.map_view {
            if end + tools <= rx - 8.0 + 1.0 {
                self.map_view_tools(ui, end, cy, map_view, actions);
            }
        }
    }
}

fn time_text(ui: &egui::Ui, row: &BarRow, x: f32, view: &View, s: &Settings) -> f32 {
    let cy = row.cy;
    let f = font(if row.narrow520 { 12.0 } else { 13.0 }, Weight::Regular);
    let progress = format_seconds(view.time);
    let total = if view.duration > 0.0 {
        format_seconds(view.duration)
    } else {
        "-:--".into()
    };
    let time = ui.painter().text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        &progress,
        f.clone(),
        style::TEXT,
    );
    let mut end = if row.narrow400 {
        time
    } else {
        ui.painter().text(
            pos2(time.right(), cy),
            Align2::LEFT_CENTER,
            format!(" / {total}"),
            f.clone(),
            style::DIM,
        )
    };
    if let (true, Some(timing)) = (
        beats_shown(s, view.map_view.is_some()) && view.loaded,
        view.timing.as_ref(),
    ) {
        let beat = timing.time_to_beat(view.time as f32) as f64;
        if beat.is_finite() {
            let dot = ui.painter().text(
                pos2(end.right(), cy),
                Align2::LEFT_CENTER,
                " · ",
                f.clone(),
                style::DIM,
            );
            end = ui.painter().text(
                pos2(dot.right(), cy),
                Align2::LEFT_CENTER,
                format_beat(beat),
                font(13.0, Weight::Bold),
                style::TEXT,
            );
        }
    }
    end.right() + 6.0 + 4.0
}
