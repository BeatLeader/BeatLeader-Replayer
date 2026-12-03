//! The timeline's graphs (web/timeline.js): the accuracy graph (or the map view's spectrogram) raised above the track
//! while hovered, the markers (small on the track at rest, at their accuracy on the raised graph), the map's bookmarks
//! and the hover label.

use std::sync::Arc;

use bsr_shell::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke};
use serde_json::Value;

use super::style::{self, font, rgba, Weight};
use super::{format_seconds, Ui};

pub const MARKER_TYPES: [&str; 8] = [
    "pause",
    "fail",
    "start",
    "maxStreak",
    "miss",
    "badCut",
    "wall",
    "bomb",
];
const GRAPH_H: f32 = 84.0;
const TOP: f32 = 18.0;
const BOTTOM: f32 = 8.0;
const MARKER_REST: f32 = 10.0;

macro_rules! marker_pngs {
    ($($t:literal),*) => {
        [$((include_bytes!(concat!("../../../../web/assets/img/", $t, "-timeline.png")).as_slice(), include_bytes!(concat!("../../../../web/assets/img/", $t, "-timeline-hover.png")).as_slice())),*]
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

#[derive(Clone, Debug)]
pub struct Marker {
    pub kind: usize,
    pub time: f64,
    pub accuracy: f64,
    pub count: f64,
    pub duration: f64,
}

/// Player.timeline()'s data as timeline.js setData keeps it.
#[derive(Clone, Debug, Default)]
pub struct TimelineData {
    /// [time, accuracy %].
    pub notes: Vec<[f64; 2]>,
    pub markers: Vec<Marker>,
    /// The graph's accuracy range.
    pub range: [f64; 2],
}

impl TimelineData {
    pub fn from_json(text: &str) -> Option<Arc<TimelineData>> {
        let v: Value = serde_json::from_str(text).ok()?;
        let notes: Vec<[f64; 2]> = v["accuracy"]
            .as_array()?
            .iter()
            .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()? * 100.0]))
            .collect();
        let (mut min, mut max) = (100.0f64, 0.0f64);
        for n in &notes {
            min = min.min(n[1]);
            max = max.max(n[1]);
        }
        if notes.is_empty() {
            (min, max) = (0.0, 100.0);
        }
        // A little air above and below the curve.
        let pad = 0.15f64.max((max - min) * 0.08);
        let mut range = [(min - pad).max(0.0), (max + pad).min(100.0)];
        if range[1] - range[0] < 0.5 {
            range = [(range[1] - 0.5).max(0.0), range[1]];
        }
        let markers = v["markers"]
            .as_array()
            .map(|m| {
                m.iter()
                    .filter_map(|m| {
                        let kind = MARKER_TYPES
                            .iter()
                            .position(|t| m["type"].as_str() == Some(t))?;
                        let num = |k: &str| {
                            m[k].as_f64()
                                .or_else(|| m[k].as_str().and_then(|s| s.parse().ok()))
                                .unwrap_or(0.0)
                        };
                        Some(Marker {
                            kind,
                            time: num("time"),
                            accuracy: num("accuracy"),
                            count: num("count"),
                            duration: num("duration"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Arc::new(TimelineData {
            notes,
            markers,
            range,
        }))
    }

    fn y(&self, top: f32, acc: f64) -> f32 {
        let [lo, hi] = self.range;
        let span = if hi - lo == 0.0 { 1.0 } else { hi - lo };
        top + TOP + (1.0 - ((acc - lo) / span) as f32) * (GRAPH_H - TOP - BOTTOM)
    }

    /// The first note after `t`.
    fn next_note(&self, t: f64) -> Option<[f64; 2]> {
        let i = self.notes.partition_point(|n| n[0] <= t);
        self.notes.get(i).copied()
    }
}

/// A map editor bookmark (ChroMapper's / MMA2's).
#[derive(Clone, Debug)]
pub struct Bookmark {
    pub time: f64,
    pub beat: f64,
    pub name: String,
    pub color: Color32,
    /// Dark text on a light colour.
    pub dark: bool,
}

/// map-view.js bookmarkCss: grey without a colour.
pub fn bookmarks_from_json(text: &str) -> Vec<Bookmark> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    v.as_array()
        .map(|l| {
            l.iter()
                .map(|b| {
                    let c: Vec<f64> = b["color"]
                        .as_array()
                        .map(|c| c.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
                        .unwrap_or_else(|| vec![0.62, 0.62, 0.66, 1.0]);
                    let to = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    Bookmark {
                        time: b["time"].as_f64().unwrap_or(0.0),
                        beat: b["beat"].as_f64().unwrap_or(0.0),
                        name: b["name"].as_str().unwrap_or("").to_owned(),
                        color: Color32::from_rgb(to(c[0]), to(c[1]), to(c[2])),
                        dark: lum > 0.55,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The setting that shows a marker type (markers.html: "Start and fail" is failMarkers).
fn shown(s: &Settings, kind: usize) -> bool {
    let t = MARKER_TYPES[kind];
    s.truthy(&if t == "start" {
        "failMarkers".to_owned()
    } else {
        format!("{t}Markers")
    })
}

fn marker_text(m: &Marker) -> String {
    let at = format_seconds(m.time);
    match MARKER_TYPES[m.kind] {
        "pause" => format!("Pause at {at} for {}", format_seconds(m.duration.trunc())),
        "fail" => format!("Failed at {at}"),
        "start" => format!("Started at {at}"),
        "maxStreak" => format!("{} streak of 115s at {at}", m.count),
        "miss" => format!("Miss at {at}"),
        "badCut" => format!("Bad cut at {at}"),
        "wall" => format!("Wall hit at {at}"),
        "bomb" => format!("Bomb hit at {at}"),
        _ => format!("Event at {at}"),
    }
}

/// A grid step for an accuracy span (percent): about three lines.
fn grid_step(span: f64) -> f64 {
    [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 25.0]
        .into_iter()
        .find(|s| span / s <= 4.0)
        .unwrap_or(50.0)
}

/// The raised graph's top and painter (its bottom 4 px above the timeline's), its dark backdrop drawn.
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

    /// The markers at rest or, `k` > 0, the raised graph (its opacity k) with the cursor at the time `hover`. `rect`: the
    /// timeline's box; `bar`: the bar (the backdrop's width).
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
        // At rest the markers sit on the track's top edge, fading out as the graph rises.
        if k < 1.0 {
            let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("timeline-markers"),
            ));
            for m in data.markers.iter().filter(|m| shown(s, m.kind)) {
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
            // Grid lines, their labels left above them.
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
            // The curve over the whole song: the first note's accuracy held from the start, the last one's to the end;
            // the played part in the accent through a clip at the playhead.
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
        // The markers at their accuracy; the ones under the cursor larger, in their hover look.
        let hx = hover.map(&x_of);
        for m in data.markers.iter().filter(|m| shown(s, m.kind)) {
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

    /// map-view.js BookmarkStrip: each bookmark a tick on the track in its colour (up to the raised graph while hovered,
    /// `k`), its name above in a label on the lower row, or the upper one where it would overlap the one before (names
    /// that fit nowhere are cut short or left out). A click on a name seeks to it: returns the seek.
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
        // The strip's bottom 2 px under the timeline's top (82 px higher while hovered), the ticks down to the track's
        // bottom.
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
                    ((super::widgets::text_width(ui, &b.name, &f)).ceil() + 12.0).min(180.0) as f64
                }
            })
            .collect();
        let items: Vec<(f64, f64)> = xs.iter().copied().zip(widths.iter().copied()).collect();
        let placed = bsr_shell::mapview::place_labels(
            &items,
            w as f64,
            4.0,
            if w < 600.0 { f64::INFINITY } else { 40.0 },
        );
        let mut seek = None;
        // Every tick first, then the names over them: an upper row's tick runs behind the lower row's names.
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
            let text = super::widgets::ellipsize(ui, &b.name, &f, lr.width() - 12.0);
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
                    bsr_shell::json::js_number((b.beat * 1000.0).round() / 1000.0),
                    super::format_seconds_precise(b.time)
                ));
            if r.clicked() {
                seek = Some(b.time);
            }
        }
        seek
    }

    /// The map view's spectrogram in the raised graph: dimmed (0.5) past the playhead, at full strength before it.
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
                [crate::spectrum::COLUMNS, crate::spectrum::ROWS],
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

    /// The hover label's text: the time (with milliseconds when beats show), the beat under the cursor (with the
    /// spectrogram), the next note's beat and accuracy; the markers under it. The head as (text, colour, bold) segments.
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
                super::format_seconds_precise(t)
            } else {
                format_seconds(t)
            },
            Color32::WHITE,
            true,
        )];
        if spectrum {
            head.push((
                format!("  beat {}", bsr_shell::json::js_to_fixed(beat(t), 2)),
                style::DIM,
                false,
            ));
        }
        let mut lines = Vec::new();
        if let Some(d) = data {
            if let Some(n) = d.next_note(t) {
                if beats {
                    head.push((
                        format!("  beat {}", bsr_shell::json::js_to_fixed(beat(n[0]), 3)),
                        style::DIM,
                        false,
                    ));
                }
                head.push((
                    format!("  {}%", bsr_shell::json::js_to_fixed(n[1], 2)),
                    Color32::WHITE,
                    false,
                ));
            }
            for m in d.markers.iter().filter(|m| shown(s, m.kind)) {
                if ((m.time / duration) as f32 * width - x).abs() < 4.0 {
                    lines.push(marker_text(m));
                }
            }
        }
        (head, lines)
    }
}
