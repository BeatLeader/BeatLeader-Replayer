use std::sync::Arc;

use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke};

use super::{Bookmark, Marker, MarkerKind, TimelineData};
use crate::ui::format::{format_seconds, format_seconds_precise};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::Ui;

const GRAPH_H: f32 = 84.0;
const TOP: f32 = 18.0;
const BOTTOM: f32 = 8.0;
const MARKER_REST: f32 = 10.0;

macro_rules! marker_pngs {
    ($($t:literal),*) => {
        [$((include_bytes!(concat!("../../../../../web/assets/img/", $t, "-timeline.png")).as_slice(), include_bytes!(concat!("../../../../../web/assets/img/", $t, "-timeline-hover.png")).as_slice())),*]
    };
}
const MARKER_PNGS: [(&[u8], &[u8]); 8] = marker_pngs!(
    "pause",
    "fail",
    "start",
    "maxStreak",
    "miss",
    "badCut",
    "wall",
    "bomb"
);

impl MarkerKind {
    fn of(marker: &Marker) -> MarkerKind {
        MarkerKind::ALL[marker.kind]
    }

    fn setting(self) -> String {
        match self {
            MarkerKind::Start => "failMarkers".to_owned(),
            kind => format!("{}Markers", kind.name()),
        }
    }
}

fn shown(s: &Settings, marker: &Marker) -> bool {
    s.truthy(&MarkerKind::of(marker).setting())
}

fn marker_text(m: &Marker) -> String {
    let at = format_seconds(m.time);
    match MarkerKind::of(m) {
        MarkerKind::Pause => format!("Pause at {at} for {}", format_seconds(m.duration.trunc())),
        MarkerKind::Fail => format!("Failed at {at}"),
        MarkerKind::Start => format!("Started at {at}"),
        MarkerKind::MaxStreak => format!("{} streak of 115s at {at}", m.count),
        MarkerKind::Miss => format!("Miss at {at}"),
        MarkerKind::BadCut => format!("Bad cut at {at}"),
        MarkerKind::Wall => format!("Wall hit at {at}"),
        MarkerKind::Bomb => format!("Bomb hit at {at}"),
    }
}

fn grid_step(span: f64) -> f64 {
    [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 25.0]
        .into_iter()
        .find(|s| span / s <= 4.0)
        .unwrap_or(50.0)
}

fn raised_graph(ui: &egui::Ui, rect: Rect, bar: Rect, k: f32, layer: &str) -> (f32, egui::Painter) {
    let top = rect.bottom() - 4.0 - GRAPH_H + (1.0 - k) * 6.0;
    let p = ui
        .painter()
        .clone()
        .with_layer_id(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique(layer),
        ))
        .with_clip_rect(Rect::from_min_max(
            pos2(bar.left(), top - 10.0),
            pos2(bar.right(), rect.bottom()),
        ));
    let backdrop = Rect::from_min_max(
        pos2(bar.left(), top - 10.0),
        pos2(bar.right(), top + GRAPH_H + 8.0),
    );
    p.rect_filled(backdrop, 0.0, rgba(8, 8, 12, 0.74).gamma_multiply(k));
    p.hline(
        backdrop.x_range(),
        backdrop.top() + 0.5,
        Stroke::new(1.0, style::BORDER.gamma_multiply(k)),
    );
    (top, p)
}

impl TimelineData {
    fn y(&self, top: f32, acc: f64) -> f32 {
        let [lo, hi] = self.range;
        let span = if hi - lo == 0.0 { 1.0 } else { hi - lo };
        top + TOP + (1.0 - ((acc - lo) / span) as f32) * (GRAPH_H - TOP - BOTTOM)
    }

    fn next_note(&self, t: f64) -> Option<[f64; 2]> {
        let i = self.notes.partition_point(|n| n[0] <= t);
        self.notes.get(i).copied()
    }
}

impl Ui {
    fn marker_textures(&mut self) -> &[(egui::TextureHandle, egui::TextureHandle)] {
        if self.markers.is_empty() {
            let load = |name: String, png: &[u8]| {
                let img = image::load_from_memory(png)
                    .map(|i| i.to_rgba8())
                    .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
                self.ctx.load_texture(
                    name,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                )
            };
            self.markers = MARKER_PNGS
                .iter()
                .enumerate()
                .map(|(k, (n, h))| {
                    (
                        load(format!("marker-{k}"), n),
                        load(format!("marker-{k}-hover"), h),
                    )
                })
                .collect();
        }
        &self.markers
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn timeline_graph(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        bar: Rect,
        data: &TimelineData,
        duration: f64,
        time: f64,
        hover: Option<f64>,
        k: f32,
        s: &Settings,
    ) {
        if !(duration > 0.0) {
            return;
        }
        let tex: Vec<(egui::TextureId, egui::TextureId)> = self
            .marker_textures()
            .iter()
            .map(|(a, b)| (a.id(), b.id()))
            .collect();
        let w = rect.width();
        let x_of = |t: f64| rect.left() + (t / duration) as f32 * w;
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if k < 1.0 {
            let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("timeline-markers"),
            ));
            for m in data.markers.iter().filter(|m| shown(s, m)) {
                let c = pos2(x_of(m.time), rect.top() + 1.0);
                p.image(
                    tex[m.kind].0,
                    Rect::from_center_size(c, vec2(MARKER_REST, MARKER_REST)),
                    uv,
                    Color32::WHITE.gamma_multiply(1.0 - k),
                );
            }
        }
        if k <= 0.0 {
            return;
        }
        let (top, p) = raised_graph(ui, rect, bar, k, "timeline-graph");
        let alpha = |c: Color32| c.gamma_multiply(k);
        if !data.notes.is_empty() {
            let [lo, hi] = data.range;
            let step = grid_step(hi - lo);
            let mut v = (lo / step).ceil() * step;
            let f = font(10.0, Weight::Semibold);
            while v <= hi + 1e-6 {
                let y = data.y(top, v).round() + 0.5;
                p.hline(
                    rect.x_range(),
                    y,
                    Stroke::new(1.0, alpha(rgba(255, 255, 255, 0.08))),
                );
                let text = format!(
                    "{}%",
                    if step < 1.0 {
                        format!("{v:.1}")
                    } else {
                        format!("{v:.0}")
                    }
                );
                p.text(
                    pos2(rect.left() + 5.0, y - 1.0),
                    Align2::LEFT_BOTTOM,
                    &text,
                    f.clone(),
                    alpha(rgba(0, 0, 0, 0.55)),
                );
                p.text(
                    pos2(rect.left() + 4.0, y - 2.0),
                    Align2::LEFT_BOTTOM,
                    &text,
                    f.clone(),
                    alpha(rgba(255, 255, 255, 0.55)),
                );
                v += step;
            }
            let mut pts = vec![pos2(rect.left(), data.y(top, data.notes[0][1]))];
            pts.extend(
                data.notes
                    .iter()
                    .map(|n| pos2(x_of(n[0]), data.y(top, n[1]))),
            );
            pts.push(pos2(
                rect.right(),
                data.y(top, data.notes[data.notes.len() - 1][1]),
            ));
            let base_y = top + GRAPH_H - BOTTOM + 2.0;
            let mut area = egui::Mesh::default();
            for w2 in pts.windows(2) {
                let i = area.vertices.len() as u32;
                for q in [w2[0], w2[1], pos2(w2[1].x, base_y), pos2(w2[0].x, base_y)] {
                    area.colored_vertex(q, Color32::WHITE);
                }
                area.add_triangle(i, i + 1, i + 2);
                area.add_triangle(i, i + 2, i + 3);
            }
            let play_x = x_of(time.clamp(0.0, duration));
            for (clip, fill, stroke) in [
                (
                    Rect::from_min_max(
                        pos2(play_x, top - 10.0),
                        pos2(rect.right() + 2.0, rect.bottom()),
                    ),
                    rgba(255, 255, 255, 0.09),
                    rgba(255, 255, 255, 0.75),
                ),
                (
                    Rect::from_min_max(
                        pos2(rect.left() - 2.0, top - 10.0),
                        pos2(play_x, rect.bottom()),
                    ),
                    rgba(232, 49, 125, 0.24),
                    style::ACCENT_HOVER,
                ),
            ] {
                let pc = p.with_clip_rect(clip.intersect(p.clip_rect()));
                let mut m = area.clone();
                for v in m.vertices.iter_mut() {
                    v.color = alpha(fill);
                }
                pc.add(egui::Shape::mesh(m));
                pc.add(egui::Shape::line(
                    pts.clone(),
                    Stroke::new(1.5, alpha(stroke)),
                ));
            }
        }
        let hx = hover.map(&x_of);
        for m in data.markers.iter().filter(|m| shown(s, m)) {
            let x = x_of(m.time);
            let near = hx.is_some_and(|h| (x - h).abs() < 4.0);
            let size = if near { 16.0 } else { 11.0 };
            let c = pos2(x, data.y(top, m.accuracy * 100.0));
            p.image(
                if near { tex[m.kind].1 } else { tex[m.kind].0 },
                Rect::from_center_size(c, vec2(size, size)),
                uv,
                alpha(Color32::WHITE),
            );
        }
        let Some(h) = hover else { return };
        let x = x_of(h).round() + 0.5;
        p.vline(
            x,
            (top + 4.0)..=(top + GRAPH_H),
            Stroke::new(1.0, alpha(rgba(255, 255, 255, 0.55))),
        );
        if let Some(n) = data.next_note(h) {
            let c = pos2(x_of(n[0]), data.y(top, n[1]));
            p.circle(
                c,
                3.5,
                alpha(Color32::WHITE),
                Stroke::new(2.0, alpha(rgba(232, 49, 125, 0.9))),
            );
        }
    }

    pub(super) fn bookmark_strip(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        list: &[Bookmark],
        duration: f64,
        k: f32,
    ) -> Option<f64> {
        if !(duration > 0.0) || list.is_empty() {
            return None;
        }
        // Over the bar but under the panels, the popovers and the cards: a layer of the bar's order, which egui paints
        // after its areas.
        let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("bookmarks"),
        ));
        let reach = 9.0 + 82.0 * k;
        let base = rect.top() + 2.0 - 82.0 * k;
        let f = font(11.0, Weight::Semibold);
        let w = rect.width();
        let xs: Vec<f64> = list
            .iter()
            .map(|b| (b.time / duration).clamp(0.0, 1.0) * w as f64)
            .collect();
        let widths: Vec<f64> = list
            .iter()
            .map(|b| {
                if b.name.is_empty() {
                    0.0
                } else {
                    ((crate::ui::widgets::text_width(ui, &b.name, &f)).ceil() + 12.0).min(180.0)
                        as f64
                }
            })
            .collect();
        let items: Vec<(f64, f64)> = xs.iter().copied().zip(widths.iter().copied()).collect();
        let placed = bsr_shell_play::mapview::place_labels(
            &items,
            w as f64,
            4.0,
            if w < 600.0 { f64::INFINITY } else { 40.0 },
        );
        let mut seek = None;
        for (i, b) in list.iter().enumerate() {
            let x = rect.left() + xs[i] as f32;
            let up = if placed[i].row == 1 { 18.0 } else { 0.0 };
            p.rect_filled(
                Rect::from_min_max(pos2(x - 1.0, base - 6.0 - up), pos2(x + 1.0, base + reach)),
                1.0,
                b.color.gamma_multiply(0.9),
            );
        }
        for (i, b) in list.iter().enumerate() {
            let row = placed[i].row;
            let up = if row == 1 { 18.0 } else { 0.0 };
            if b.name.is_empty() || row < 0 {
                continue;
            }
            let lr = Rect::from_min_size(
                pos2(rect.left() + placed[i].left as f32, base - 6.0 - 16.0 - up),
                vec2(placed[i].width as f32, 16.0),
            );
            p.rect_filled(lr, 4.0, b.color);
            let text = crate::ui::widgets::ellipsize(ui, &b.name, &f, lr.width() - 12.0);
            p.with_clip_rect(lr).text(
                pos2(lr.left() + 6.0, lr.center().y),
                Align2::LEFT_CENTER,
                text,
                f.clone(),
                if b.dark {
                    Color32::from_rgb(0x12, 0x12, 0x18)
                } else {
                    Color32::WHITE
                },
            );
            let r = ui
                .interact(lr, egui::Id::unique("bookmark").with(i), egui::Sense::CLICK)
                .on_hover_text(format!(
                    "{} · beat {} · {}",
                    if b.name.is_empty() {
                        "Bookmark"
                    } else {
                        &b.name
                    },
                    bsr_shell_core::number::js_number((b.beat * 1000.0).round() / 1000.0),
                    format_seconds_precise(b.time)
                ));
            if r.clicked() {
                seek = Some(b.time);
            }
        }
        seek
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn spectrum_graph(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        bar: Rect,
        px: &Arc<Vec<u8>>,
        duration: f64,
        time: f64,
        k: f32,
    ) {
        if k <= 0.0 {
            return;
        }
        let key = Arc::as_ptr(px) as usize;
        if self.spectrum_tex.as_ref().map(|t| t.0) != Some(key) {
            let img = egui::ColorImage::from_rgba_unmultiplied(
                [
                    crate::audio::spectrogram::COLUMNS,
                    crate::audio::spectrogram::ROWS,
                ],
                px,
            );
            self.spectrum_tex = Some((
                key,
                self.ctx
                    .load_texture("spectrum", img, egui::TextureOptions::LINEAR),
            ));
        }
        let tex = self.spectrum_tex.as_ref().unwrap().1.id();
        let (top, p) = raised_graph(ui, rect, bar, k, "spectrum-graph");
        let img = Rect::from_min_max(
            pos2(rect.left(), top + 6.0),
            pos2(rect.right(), top + GRAPH_H - BOTTOM + 2.0),
        );
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let play_x = if duration > 0.0 {
            rect.left() + ((time / duration).clamp(0.0, 1.0)) as f32 * rect.width()
        } else {
            rect.left()
        };
        p.with_clip_rect(
            Rect::from_min_max(pos2(play_x, img.top()), img.max).intersect(p.clip_rect()),
        )
        .image(tex, img, uv, Color32::WHITE.gamma_multiply(0.5 * k));
        p.with_clip_rect(
            Rect::from_min_max(img.min, pos2(play_x, img.bottom())).intersect(p.clip_rect()),
        )
        .image(tex, img, uv, Color32::WHITE.gamma_multiply(k));
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn timeline_label(
        data: Option<&TimelineData>,
        timing: Option<&bsr_format::timing::BpmTimeline>,
        spectrum: bool,
        beats: bool,
        x: f32,
        width: f32,
        duration: f64,
        s: &Settings,
    ) -> (Vec<(String, Color32, bool)>, Vec<String>) {
        let t = (x / width) as f64 * duration;
        let beat = |time: f64| timing.map_or(0.0, |tm| tm.time_to_beat(time as f32) as f64);
        let mut head = vec![(
            if beats {
                format_seconds_precise(t)
            } else {
                format_seconds(t)
            },
            Color32::WHITE,
            true,
        )];
        if spectrum {
            head.push((
                format!("  beat {}", bsr_shell_core::number::js_to_fixed(beat(t), 2)),
                style::DIM,
                false,
            ));
        }
        let mut lines = Vec::new();
        if let Some(d) = data {
            if let Some(n) = d.next_note(t) {
                if beats {
                    head.push((
                        format!(
                            "  beat {}",
                            bsr_shell_core::number::js_to_fixed(beat(n[0]), 3)
                        ),
                        style::DIM,
                        false,
                    ));
                }
                head.push((
                    format!("  {}%", bsr_shell_core::number::js_to_fixed(n[1], 2)),
                    Color32::WHITE,
                    false,
                ));
            }
            for m in d.markers.iter().filter(|m| shown(s, m)) {
                if ((m.time / duration) as f32 * width - x).abs() < 4.0 {
                    lines.push(marker_text(m));
                }
            }
        }
        (head, lines)
    }
}
