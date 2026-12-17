//! The tool's bar at the top: the range, the clip's size, rate and format and Make; the clip on its way; the clip saved.

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use super::{aspect, ClipEdit, FULL};
use crate::app::clip::{ClipAction, ClipStatus, ClipView};
use crate::render::{ClipFormat, CLIP_RATES, CLIP_SIZES};
use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, glass, hint, pill, segmented, text_width};
use crate::ui::{Action, Ui, View};

const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const ROW_H: f32 = 30.0;
const HINT_W: f32 = 360.0;
const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
const HINT: &str =
    "Drag on the view to frame it, and the handles on the timeline to set its start and end.";

/// 83.25 -> "1:23.3".
pub(super) fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

pub(super) fn megabytes(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("{:.0} kB", bytes as f64 / 1e3)
    } else {
        format!("{:.1} MB", bytes as f64 / 1e6)
    }
}

fn button(ui: &egui::Ui, x: f32, y: f32, label: &str, accent: bool, name: &str) -> (f32, bool) {
    let f = font(13.0, Weight::Regular);
    let bw = text_width(ui, label, &f) + 28.0;
    let rect = Rect::from_min_size(pos2(x, y), vec2(bw, ROW_H));
    let response = pill(ui, rect, Id::unique("clip").with(name), label, accent, 13.0);
    widgets::probe(ui, || format!("clip:{name}"), rect, None);
    (bw, widgets::activated(&response))
}

fn button_width(ui: &egui::Ui, label: &str) -> f32 {
    text_width(ui, label, &font(13.0, Weight::Regular)) + 28.0
}

fn segments_width(ui: &egui::Ui, labels: &[String]) -> f32 {
    labels
        .iter()
        .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
        .sum::<f32>()
        + 6.0
}

/// The bar's inside: its left and right, the top of the next row, and the width the rows take.
struct Inside {
    x: f32,
    right: f32,
    y: f32,
    width: f32,
}

impl Ui {
    /// True when the tool closes.
    pub(super) fn clip_bar(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        edit: &mut ClipEdit,
        view: &View,
        actions: &mut Vec<Action>,
    ) -> bool {
        let clip = &view.clip;
        let sizes: Vec<String> = CLIP_SIZES.iter().map(|s| format!("{s} px")).collect();
        let rates: Vec<String> = CLIP_RATES.iter().map(|f| format!("{f} fps")).collect();
        let formats: Vec<String> = ClipFormat::ALL
            .iter()
            .map(|f| f.label().to_owned())
            .collect();
        let make = format!("Make {}", clip.format.label());
        let choices_w = (segments_width(ui, &sizes) + GAP + segments_width(ui, &rates)).max(
            segments_width(ui, &formats)
                + GAP
                + button_width(ui, "Whole view")
                + GAP
                + button_width(ui, &make),
        );
        let inner = match &clip.status {
            ClipStatus::Done { .. } => 380.0f32,
            ClipStatus::Loading | ClipStatus::Rendering(_) => 320.0,
            _ => choices_w.max(HINT_W),
        }
        .min(screen.width() - 2.0 * style::GUTTER - 2.0 * PAD);
        let small = font(12.0, Weight::Regular);
        let error = match &clip.status {
            ClipStatus::Failed(error) => Some(error.as_str()),
            _ => None,
        };
        let text_h = |text: &str, font: &egui::FontId| {
            ui.painter()
                .layout(text.to_owned(), font.clone(), style::DIM, inner)
                .size()
                .y
        };
        let h = match &clip.status {
            ClipStatus::Done { .. } => ROW_H + GAP + 18.0 + GAP + ROW_H,
            ClipStatus::Loading | ClipStatus::Rendering(_) => ROW_H + GAP + 3.0,
            _ => {
                3.0 * ROW_H
                    + 3.0 * GAP
                    + error.map_or(0.0, |e| text_h(e, &small) + GAP)
                    + text_h(HINT, &small)
            }
        } + 2.0 * PAD;
        let top = screen.top() + 12.0 + ui.ctx().input(|i| i.safe_area_insets().0.top);
        let rect = Rect::from_min_size(
            pos2(screen.center().x - inner / 2.0 - PAD, top),
            vec2(inner + 2.0 * PAD, h),
        );
        self.places.panels.push(rect);
        egui::Area::new(Id::unique("clip-bar"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, 14.0, style::PANEL);
                widgets::probe(ui, || "clip:bar".to_owned(), rect, None);
                let inside = Inside {
                    x: rect.left() + PAD,
                    right: rect.right() - PAD,
                    y: rect.top() + PAD,
                    width: inner,
                };
                match &clip.status {
                    ClipStatus::Done { file, bytes, size } => {
                        let line = format!("{} · {}×{}", megabytes(*bytes), size.0, size.1);
                        self.clip_saved(ui, inside, clip.format.label(), file, &line, actions)
                    }
                    ClipStatus::Loading | ClipStatus::Rendering(_) => {
                        clip_making(ui, inside, &clip.status, clip.format.label(), actions);
                        false
                    }
                    ClipStatus::Idle | ClipStatus::Failed(_) => {
                        let choices = Choices {
                            sizes: &sizes,
                            rates: &rates,
                            formats: &formats,
                            make: &make,
                            error,
                            aspect: aspect(screen),
                        };
                        self.clip_choices(ui, inside, edit, clip, choices, actions)
                    }
                }
            })
            .inner
    }

    /// The bar's ✕ at the row at `y`: true when clicked.
    fn clip_close_button(&mut self, ui: &egui::Ui, right: f32, y: f32) -> bool {
        let b = Rect::from_min_size(pos2(right - 28.0, y + 2.0), vec2(28.0, 26.0));
        let resp = ui
            .interact(b, Id::unique("clip-close"), Sense::CLICK)
            .on_hover_text("Close (Esc)");
        widgets::probe(ui, || "clip:close".to_owned(), b, None);
        if resp.hovered() {
            ui.painter().rect_filled(b, 7.0, style::HOVER);
        }
        self.icons.paint(
            ui,
            Icon::Xmark,
            Rect::from_center_size(b.center(), vec2(14.0, 14.0)),
            style::TEXT,
        );
        resp.clicked()
    }

    /// "WebP saved", its length, size and name, Open WebP, Show folder and Change; true when the tool closes.
    fn clip_saved(
        &mut self,
        ui: &egui::Ui,
        inside: Inside,
        label: &str,
        file: &str,
        line: &str,
        actions: &mut Vec<Action>,
    ) -> bool {
        let Inside {
            x,
            right,
            mut y,
            width,
        } = inside;
        let painter = ui.painter();
        let small = font(12.0, Weight::Regular);
        let saved = format!("{label} saved");
        painter.text(
            pos2(x, y + ROW_H / 2.0),
            Align2::LEFT_CENTER,
            &saved,
            font(13.0, Weight::Bold),
            style::TEXT,
        );
        let lx = x + text_width(ui, &saved, &font(13.0, Weight::Bold)) + GAP;
        painter.text(
            pos2(lx, y + ROW_H / 2.0),
            Align2::LEFT_CENTER,
            line,
            font(13.0, Weight::Regular),
            style::DIM,
        );
        let close = self.clip_close_button(ui, right, y);
        y += ROW_H + GAP;
        painter.text(
            pos2(x, y + 9.0),
            Align2::LEFT_CENTER,
            ellipsize(ui, file, &small, width),
            small.clone(),
            style::DIM,
        );
        y += 18.0 + GAP;
        let mut bx = x;
        let open = format!("Open {label}");
        for (label, accent, name, action) in [
            (open.as_str(), true, "open", ClipAction::OpenFile),
            ("Show folder", false, "folder", ClipAction::OpenFolder),
            ("Change", false, "again", ClipAction::Again),
        ] {
            let (bw, clicked) = button(ui, bx, y, label, accent, name);
            if clicked {
                actions.push(Action::Clip(action));
            }
            bx += bw + GAP;
        }
        close
    }
}

/// "Loading the replay…" or "Making the WebP… 42%" with Cancel, and the bar of the frames made.
fn clip_making(
    ui: &egui::Ui,
    inside: Inside,
    status: &ClipStatus,
    label: &str,
    actions: &mut Vec<Action>,
) {
    let Inside {
        x,
        right,
        mut y,
        width,
    } = inside;
    let painter = ui.painter();
    let (text, part) = match status {
        ClipStatus::Rendering(part) => (
            format!("Making the {label}… {:.0}%", (part * 100.0).floor()),
            *part as f32,
        ),
        _ => ("Loading the replay…".to_owned(), 0.0),
    };
    painter.text(
        pos2(x, y + ROW_H / 2.0),
        Align2::LEFT_CENTER,
        text,
        font(13.0, Weight::Regular),
        style::DIM,
    );
    let bw = button_width(ui, "Cancel");
    if button(ui, right - bw, y, "Cancel", false, "cancel").1 {
        actions.push(Action::Clip(ClipAction::Cancel));
    }
    y += ROW_H + GAP;
    let bar = Rect::from_min_size(pos2(x, y), vec2(width, 3.0));
    painter.rect_filled(bar, 1.5, rgba(255, 255, 255, 0.1));
    painter.rect_filled(
        Rect::from_min_size(bar.min, vec2(bar.width() * part, 3.0)),
        1.5,
        style::ACCENT,
    );
    widgets::probe(ui, || "clip:progress".to_owned(), bar, None);
}

/// The size, rate and format labels, Make's, the failed clip's error if any, and the view's width / height.
struct Choices<'a> {
    sizes: &'a [String],
    rates: &'a [String],
    formats: &'a [String],
    make: &'a str,
    error: Option<&'a str>,
    aspect: f64,
}

impl Ui {
    /// The range, the clip's size and rate, its format, Whole view and Make, then the error and the hint; true when the
    /// tool closes.
    fn clip_choices(
        &mut self,
        ui: &egui::Ui,
        inside: Inside,
        edit: &mut ClipEdit,
        clip: &ClipView,
        choices: Choices,
        actions: &mut Vec<Action>,
    ) -> bool {
        let Inside {
            x,
            right,
            mut y,
            width,
        } = inside;
        let painter = ui.painter();
        let bold = font(13.0, Weight::Bold);
        self.icons.paint(
            ui,
            Icon::Scissors,
            Rect::from_center_size(pos2(x + 7.0, y + ROW_H / 2.0), vec2(14.0, 14.0)),
            style::TEXT,
        );
        painter.text(
            pos2(x + 20.0, y + ROW_H / 2.0),
            Align2::LEFT_CENTER,
            "Clip",
            bold.clone(),
            style::TEXT,
        );
        let range = format!(
            "{} – {} · {:.1} s",
            clock(edit.from),
            clock(edit.until),
            edit.until - edit.from
        );
        painter.text(
            pos2(
                x + 20.0 + text_width(ui, "Clip", &bold) + GAP,
                y + ROW_H / 2.0,
            ),
            Align2::LEFT_CENTER,
            range,
            font(13.0, Weight::Regular),
            style::DIM,
        );
        let close = self.clip_close_button(ui, right, y);
        y += ROW_H + GAP;
        let labels: Vec<&str> = choices.sizes.iter().map(String::as_str).collect();
        let chosen = CLIP_SIZES.iter().position(|s| *s == clip.size).unwrap_or(1);
        let (seg, clicked) = segmented(
            ui,
            pos2(x, y),
            Id::unique("clip-size"),
            &labels,
            chosen,
            false,
            12.0,
        );
        if let Some(k) = clicked {
            actions.push(Action::Clip(ClipAction::Size(CLIP_SIZES[k])));
        }
        let labels: Vec<&str> = choices.rates.iter().map(String::as_str).collect();
        let chosen = CLIP_RATES.iter().position(|f| *f == clip.fps).unwrap_or(1);
        let (_, clicked) = segmented(
            ui,
            pos2(seg.right() + GAP, y),
            Id::unique("clip-fps"),
            &labels,
            chosen,
            false,
            12.0,
        );
        if let Some(k) = clicked {
            actions.push(Action::Clip(ClipAction::Fps(CLIP_RATES[k])));
        }
        y += ROW_H + GAP;
        let labels: Vec<&str> = choices.formats.iter().map(String::as_str).collect();
        let chosen = ClipFormat::ALL
            .iter()
            .position(|f| *f == clip.format)
            .unwrap_or(0);
        let (seg, clicked) = segmented(
            ui,
            pos2(x, y),
            Id::unique("clip-format"),
            &labels,
            chosen,
            false,
            12.0,
        );
        if let Some(k) = clicked {
            actions.push(Action::Clip(ClipAction::Format(ClipFormat::ALL[k])));
        }
        let mut bx = seg.right() + GAP;
        if edit.rect != FULL {
            let (bw, clicked) = button(ui, bx, y, "Whole view", false, "whole");
            if clicked {
                edit.rect = FULL;
            }
            bx += bw + GAP;
        }
        if button(ui, bx, y, choices.make, true, "make").1 {
            actions.push(Action::Clip(ClipAction::Make {
                from: edit.from,
                until: edit.until,
                crop: edit.crop(),
                aspect: choices.aspect,
            }));
        }
        y += ROW_H + GAP;
        if let Some(error) = choices.error {
            y += hint(ui, pos2(x, y), width, error, ERROR) + GAP;
        }
        hint(ui, pos2(x, y), width, HINT, style::DIM);
        close
    }
}
