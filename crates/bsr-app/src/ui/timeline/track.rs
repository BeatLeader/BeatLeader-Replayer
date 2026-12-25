use std::sync::Arc;

use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::Bookmark;
use crate::ui::format::beats_shown;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, text_width, Motion};
use crate::ui::{Action, Ui, View};

const BOOKMARK_HOVER_PX: f32 = 6.0;
const SWITCH_STRIPE_SECONDS: f64 = 1.1;

fn shown_bookmarks<'a>(view: &'a View, s: &Settings) -> Option<&'a Arc<Vec<Bookmark>>> {
    view.bookmarks
        .as_ref()
        .filter(|_| view.map_view.is_some() && s.truthy("mapBookmarks"))
}

fn graph_rise(ui: &egui::Ui, id: &str, hot: bool) -> f32 {
    widgets::ease(widgets::anim(
        ui.ctx(),
        Id::unique(id),
        hot,
        if hot { 0.18 } else { 0.16 },
    ))
}

impl Ui {
    pub(in crate::ui) fn seek_track(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        bar: Rect,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let r = ui.interact(rect, Id::unique("timeline"), Sense::CLICK | Sense::DRAG);
        widgets::probe(ui, || "timeline".to_owned(), rect, None);
        let hot = r.hovered() || r.dragged();
        let k = widgets::ease(widgets::anim(
            ui.ctx(),
            Id::unique("timeline-hot"),
            hot,
            0.14,
        ));
        let spectrum = view.spectrum.clone().filter(|_| view.map_view.is_some());
        if let Some(data) = view.timeline.clone() {
            let rise = graph_rise(ui, "timeline-graph", hot);
            let hover = r.hover_pos().map(|p| {
                ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * view.duration
            });
            self.timeline_graph(
                ui,
                rect,
                bar,
                &data,
                view.duration,
                view.time,
                hover,
                if spectrum.is_some() { 0.0 } else { rise },
                s,
            );
        }
        if let Some(pixels) = &spectrum {
            let rise = graph_rise(ui, "spectrum-graph", hot);
            self.spectrum_graph(ui, rect, bar, pixels, view.duration, view.time, rise);
        }
        if let Some(bookmarks) = shown_bookmarks(view, s) {
            let rise = widgets::ease(widgets::anim(
                ui.ctx(),
                Id::unique("bookmarks-up"),
                hot,
                0.22,
            ));
            if let Some(t) = self.bookmark_strip(ui, rect, bookmarks, view.duration, rise) {
                actions.push(Action::Seek(t));
            }
        }
        let (top, h) = (7.0 - 1.5 * k, 4.0 + 3.0 * k);
        let track = Rect::from_min_size(pos2(rect.left(), rect.top() + top), vec2(rect.width(), h));
        ui.painter()
            .rect_filled(track, 4.0, rgba(255, 255, 255, 0.16));
        if let Some((fraction, title)) = &view.buffered {
            let w = track.width() * fraction.clamp(0.0, 1.0);
            let loaded = Rect::from_min_max(track.min, pos2(track.left() + w, track.bottom()));
            ui.painter()
                .with_clip_rect(loaded)
                .rect_filled(track, 4.0, rgba(255, 255, 255, 0.28));
            widgets::probe(ui, || format!("buffered:{title}"), loaded, None);
            if r.hover_pos().is_some_and(|p| p.x <= loaded.right()) {
                r.clone().on_hover_text(title.as_str());
            }
        }
        let played = if view.duration > 0.0 {
            (view.time / view.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        if played > 0.0 {
            let played_rect = Rect::from_min_max(
                track.min,
                pos2(track.left() + track.width() * played, track.bottom()),
            );
            ui.painter()
                .with_clip_rect(played_rect)
                .rect_filled(track, 4.0, style::ACCENT);
        }
        if view.switching {
            paint_switching(ui, track);
        }
        let to_time =
            |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * view.duration;
        if k > 0.0 {
            let knob = pos2(track.left() + track.width() * played, rect.top() + 9.0);
            ui.painter()
                .circle_filled(knob, 6.5 * k + 3.0 * k, rgba(232, 49, 125, 0.5));
            ui.painter().circle_filled(knob, 6.5 * k, Color32::WHITE);
        }
        self.timeline_hover = r.hover_pos().map(|p| to_time(p.x));
        let pressed = r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let pointer_time = r
            .interact_pointer_pos()
            .filter(|_| view.duration > 0.0)
            .map(|pos| to_time(pos.x));
        self.timeline_press = pointer_time.filter(|_| pressed);
        let released_unseen = r.clicked() && self.timeline_press_before.is_none();
        if self
            .timeline_press
            .is_some_and(|t| self.timeline_press_before != Some(t))
            || released_unseen
        {
            if let Some(t) = pointer_time {
                actions.push(Action::Seek(t));
            }
        }
        if let (Some(hover_time), Some(pos)) = (self.timeline_hover, r.hover_pos()) {
            if view.duration > 0.0 {
                let label = hover_label(ui, rect, pos, view, s, spectrum.is_some());
                if timeline_preview_enabled(view, s) {
                    const PREVIEW_W: f32 = 200.0;
                    const PREVIEW_H: f32 = 128.0;
                    const PREVIEW_GAP: f32 = 6.0;
                    let cx = pos.x.clamp(
                        rect.left() + PREVIEW_W / 2.0,
                        (rect.right() - PREVIEW_W / 2.0).max(rect.left() + PREVIEW_W / 2.0),
                    );
                    let preview_rect = Rect::from_min_size(
                        pos2(cx - PREVIEW_W / 2.0, label.top() - PREVIEW_GAP - PREVIEW_H),
                        vec2(PREVIEW_W, PREVIEW_H),
                    );
                    if preview_rect.top() >= 4.0 {
                        let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
                            egui::Order::Tooltip,
                            Id::unique("timeline-preview-frame"),
                        ));
                        p.rect_stroke(
                            preview_rect,
                            9.0,
                            Stroke::new(1.0, style::BORDER),
                            StrokeKind::Outside,
                        );
                        self.timeline_preview =
                            Some((hover_time, preview_rect, ui.ctx().viewport_rect()));
                    }
                }
            }
        }
        self.clip_range(ui, rect, view, actions);
    }
}

fn paint_switching(ui: &egui::Ui, track: Rect) {
    let clip = ui.painter().with_clip_rect(track);
    widgets::probe(ui, || "timeline:switching".to_owned(), track, None);
    if widgets::motion() == Motion::Off {
        clip.rect_filled(track, 4.0, rgba(255, 255, 255, 0.2));
        return;
    }
    ui.ctx().request_repaint();
    let phase = (ui.ctx().input(|i| i.time) % SWITCH_STRIPE_SECONDS / SWITCH_STRIPE_SECONDS) as f32;
    let stripe_w = track.width() * 0.3;
    let x0 = track.left() + stripe_w * (-1.0 + 4.4 * phase);
    let stripe = Rect::from_min_size(pos2(x0, track.top()), vec2(stripe_w, track.height()));
    let mut mesh = egui::Mesh::default();
    for ((fa, aa), (fb, ab)) in [
        ((0.0f32, 0.0f32), (0.5f32, 0.45f32)),
        ((0.5, 0.45), (1.0, 0.0)),
    ] {
        let (xa, xb) = (stripe.left() + stripe_w * fa, stripe.left() + stripe_w * fb);
        let (ca, cb) = (rgba(255, 255, 255, aa), rgba(255, 255, 255, ab));
        let i = mesh.vertices.len() as u32;
        for (x, y, c) in [
            (xa, stripe.top(), ca),
            (xb, stripe.top(), cb),
            (xb, stripe.bottom(), cb),
            (xa, stripe.bottom(), ca),
        ] {
            mesh.colored_vertex(pos2(x, y), c);
        }
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    }
    clip.add(egui::Shape::mesh(mesh));
}

fn timeline_preview_enabled(view: &View, s: &Settings) -> bool {
    if !view.loaded || view.duration <= 0.0 {
        return false;
    }
    match s.get("timelineNotePreview").and_then(|v| v.as_str()) {
        Some("off") => false,
        Some("on") => true,
        _ => {
            !view.zen_pill
                && view.notes != crate::ui::NotesChoice::Zen
                && !view.hidden.contains(&"notes")
        }
    }
}

fn hover_label(
    ui: &egui::Ui,
    rect: Rect,
    pos: egui::Pos2,
    view: &View,
    s: &Settings,
    spectrum_shown: bool,
) -> Rect {
    let x = (pos.x - rect.left()).clamp(0.0, rect.width());
    let beats = beats_shown(s, view.map_view.is_some());
    let (head, lines) = Ui::timeline_label(
        view.timeline.as_deref(),
        view.timing.as_deref(),
        spectrum_shown,
        beats,
        x,
        rect.width(),
        view.duration,
        s,
    );
    let mut tags: Vec<(String, Color32, bool)> = Vec::new();
    if let Some(bookmarks) = shown_bookmarks(view, s) {
        for b in bookmarks.iter() {
            let bx = (b.time / view.duration).clamp(0.0, 1.0) as f32 * rect.width();
            if (bx - x).abs() <= BOOKMARK_HOVER_PX {
                tags.push((
                    if b.name.is_empty() {
                        "Bookmark".to_owned()
                    } else {
                        b.name.clone()
                    },
                    b.color,
                    b.dark,
                ));
            }
        }
    }
    let (bold, f) = (font(12.0, Weight::Bold), font(12.0, Weight::Regular));
    let segment_w = |ui: &egui::Ui, (t, _, is_bold): &(String, Color32, bool)| {
        text_width(ui, t, if *is_bold { &bold } else { &f })
    };
    let head_w: f32 = head.iter().map(|segment| segment_w(ui, segment)).sum();
    let w = lines
        .iter()
        .map(|l| text_width(ui, l, &f))
        .chain(tags.iter().map(|t| text_width(ui, &t.0, &f) + 10.0))
        .fold(head_w, f32::max)
        + 18.0;
    let h = 10.0 + 16.0 * (1 + lines.len()) as f32 + 18.0 * tags.len() as f32;
    let above = if view.timeline.is_some() || spectrum_shown {
        100.0
    } else {
        6.0
    };
    let label = Rect::from_min_size(
        pos2(
            pos.x
                .clamp(rect.left() + w / 2.0 - 2.0, rect.right() - w / 2.0 + 2.0)
                - w / 2.0,
            rect.top() - above - h,
        ),
        vec2(w, h),
    );
    let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::unique("timeline-label"),
    ));
    p.rect_filled(label, 9.0, style::PANEL);
    p.rect_stroke(
        label,
        9.0,
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
    let mut y = label.top() + 5.0 + 8.0;
    let mut hx = label.left() + 9.0;
    for segment in &head {
        let r = p.text(
            pos2(hx, y),
            Align2::LEFT_CENTER,
            &segment.0,
            if segment.2 { bold.clone() } else { f.clone() },
            segment.1,
        );
        hx = r.right();
    }
    for l in lines {
        y += 16.0;
        p.text(
            pos2(label.left() + 9.0, y),
            Align2::LEFT_CENTER,
            l,
            f.clone(),
            Color32::WHITE,
        );
    }
    for (name, color, dark) in &tags {
        y += 18.0;
        let tw = text_width(ui, name, &f) + 10.0;
        let tag = Rect::from_min_size(pos2(label.left() + 9.0, y - 8.0), vec2(tw, 16.0));
        p.rect_filled(tag, 4.0, *color);
        p.text(
            pos2(tag.left() + 5.0, y),
            Align2::LEFT_CENTER,
            name,
            f.clone(),
            if *dark {
                Color32::from_rgb(0x12, 0x12, 0x18)
            } else {
                Color32::WHITE
            },
        );
    }
    label
}
