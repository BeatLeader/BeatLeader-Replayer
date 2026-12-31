use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use super::rows::{paint_range_value, PaneCtx};
use crate::app::render_queue::{RenderAction, RenderJobView, RenderView};
use crate::render::queue::Status;
use crate::render::{
    bitrate_text, estimate_text, slider_kbps, slider_position, Quality, FRAME_RATES, HEIGHTS,
};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, hint, pill, range_row, row, segmented, text_width};
use crate::ui::{Action, Ui};

const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
const EMPTY: &str = "Add this replay to render it as a video file.";
const NO_REPLAY: &str = "Open a replay to add it here.";
const SHAPE_NOTE: &str = "For videos added from now on.";
const SETTINGS_NOTE: &str = "Each video uses your settings as they were on render start.";
const JOB_H: f32 = 52.0;
/// The Bitrate slider's step: each one moves the snapped kbps.
const BITRATE_STEP: f64 = 0.01;
/// The widest bitrate the row shows.
const WIDEST_BITRATE: &str = "200 Mbps";
/// The dropdown's list is at least this wide: the box matches it, so the list stays under it.
const DROPDOWN_LIST_W: f32 = 120.0;

fn height_label(height: u32) -> String {
    if height == 2160 {
        "4K".to_owned()
    } else {
        format!("{height}p")
    }
}

fn minutes_left(seconds: f64) -> String {
    let minutes = (seconds / 60.0).ceil();
    if minutes <= 1.0 {
        "under a minute left".to_owned()
    } else {
        format!("{minutes:.0} min left")
    }
}

fn status_text(job: &RenderJobView) -> (String, Color32) {
    match &job.status {
        Status::Waiting => ("Waiting".into(), style::FAINT),
        Status::Loading => ("Loading the replay…".into(), style::DIM),
        Status::Rendering { done, total, speed } => {
            let percent = if *total > 0.0 {
                (done / total * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let mut text = format!("Rendering {percent:.0}%");
            if *speed > 0.0 {
                text += &format!(
                    " · {speed:.1}× speed · {}",
                    minutes_left((total - done).max(0.0) / speed)
                );
            }
            (text, style::DIM)
        }
        Status::Done => (format!("Done · {}", job.file), style::DIM),
        Status::Failed(error) => (format!("Failed: {error}"), ERROR),
    }
}

fn button(ui: &egui::Ui, x: f32, y: f32, label: &str, accent: bool, name: &str) -> (f32, bool) {
    let f = font(13.0, Weight::Regular);
    let bw = text_width(ui, label, &f) + 28.0;
    let rect = Rect::from_min_size(pos2(x, y), vec2(bw, 30.0));
    let response = pill(
        ui,
        rect,
        Id::unique("render").with(name),
        label,
        accent,
        13.0,
    );
    widgets::probe(ui, || format!("render:{name}"), rect, None);
    (bw, widgets::activated(&response))
}

fn job_row(
    ui: &egui::Ui,
    y: &mut f32,
    x: f32,
    w: f32,
    job: &RenderJobView,
) -> Option<RenderAction> {
    let mut buttons = vec![("Remove", RenderAction::Remove(job.id))];
    match job.status {
        Status::Done => buttons.insert(0, ("Open", RenderAction::OpenVideo(job.id))),
        Status::Failed(_) => buttons.insert(0, ("Retry", RenderAction::Retry(job.id))),
        _ => {}
    }
    let mut chosen = None;
    let small = font(12.0, Weight::Regular);
    let mut right = x + w;
    for (label, action) in buttons.iter().rev() {
        let bw = text_width(ui, label, &small) + 22.0;
        right -= bw;
        let rect = Rect::from_min_size(pos2(right, *y + 11.0), vec2(bw, 26.0));
        let response = pill(
            ui,
            rect,
            Id::unique("render-job").with(job.id).with(*label),
            label,
            false,
            12.0,
        );
        widgets::probe(
            ui,
            || format!("render:job{}:{}", job.id, label.to_lowercase()),
            rect,
            None,
        );
        if widgets::activated(&response) {
            chosen = Some(*action);
        }
        right -= 6.0;
    }
    let text_w = (right - x - 8.0).max(40.0);
    let f = font(13.0, Weight::Regular);
    let painter = ui.painter();
    painter.text(
        pos2(x, *y + 6.0),
        Align2::LEFT_TOP,
        ellipsize(ui, &job.title, &f, text_w),
        f,
        style::TEXT,
    );
    let (status, color) = status_text(job);
    let status_rect = Rect::from_min_size(pos2(x, *y + 26.0), vec2(text_w, 16.0));
    painter.text(
        status_rect.min,
        Align2::LEFT_TOP,
        ellipsize(ui, &status, &small, text_w),
        small,
        color,
    );
    if let Status::Failed(error) = &job.status {
        ui.interact(
            status_rect,
            Id::unique("render-error").with(job.id),
            Sense::hover(),
        )
        .on_hover_text(error);
    }
    widgets::probe(
        ui,
        || format!("render:job{}", job.id),
        Rect::from_min_size(pos2(x, *y), vec2(text_w, JOB_H)),
        Some(job.status == Status::Done),
    );
    if let Status::Rendering { done, total, .. } = job.status {
        let bar = Rect::from_min_size(pos2(x, *y + 45.0), vec2(text_w, 3.0));
        let part = if total > 0.0 {
            (done / total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        painter.rect_filled(bar, 1.5, rgba(255, 255, 255, 0.1));
        painter.rect_filled(
            Rect::from_min_size(bar.min, vec2(bar.width() * part, bar.height())),
            1.5,
            style::ACCENT,
        );
    }
    *y += JOB_H;
    chosen
}

fn choice_row(
    ui: &egui::Ui,
    y: &mut f32,
    cx: PaneCtx,
    label: &str,
    labels: &[&str],
    chosen: usize,
    name: &str,
) -> Option<usize> {
    let r = Rect::from_min_size(pos2(cx.left, *y), vec2(cx.width, 36.0));
    row(ui, r, label);
    let seg_w = labels
        .iter()
        .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
        .sum::<f32>()
        + 6.0;
    let (rect, clicked) = segmented(
        ui,
        pos2(r.right() - 10.0 - seg_w, r.center().y - 14.0),
        Id::unique("render").with(name),
        labels,
        chosen,
        false,
        12.0,
    );
    widgets::probe(ui, || format!("render:{name}"), rect, Some(chosen > 0));
    *y += 38.0;
    clicked
}

/// The Bitrate slider: dragging it makes the quality Custom.
fn bitrate_row(ui: &egui::Ui, y: &mut f32, cx: PaneCtx, render: &RenderView) -> Option<u32> {
    let r = Rect::from_min_size(pos2(cx.left, *y), vec2(cx.width, 36.0));
    *y += 38.0;
    let (_, range_w) = range_row(ui, r, "Bitrate", widgets::RANGE_VALUE_W);
    let value_w = text_width(ui, WIDEST_BITRATE, &font(12.0, Weight::Regular)).max(42.0);
    let slider = Rect::from_min_size(
        pos2(
            r.right() - 10.0 - value_w - 12.0 - range_w,
            r.center().y - 12.0,
        ),
        vec2(range_w, 24.0),
    );
    let moved = widgets::range(
        ui,
        slider,
        Id::unique("render-bitrate"),
        slider_position(render.bitrate),
        0.0,
        1.0,
        BITRATE_STEP,
    );
    paint_range_value(ui, r, bitrate_text(render.bitrate));
    widgets::probe(ui, || "render:bitrate".into(), slider, None);
    let kbps = slider_kbps(moved?);
    (render.quality != Quality::Custom || kbps.saturating_mul(1000) != render.bitrate)
        .then_some(kbps)
}

impl Ui {
    /// The codecs' dropdown, where more than one encodes.
    fn codec_row(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        render: &RenderView,
    ) -> Option<RenderAction> {
        let codecs = render.codecs.as_ref().filter(|c| c.len() > 1)?;
        let r = Rect::from_min_size(pos2(cx.left, *y), vec2(cx.width, 36.0));
        *y += 38.0;
        row(ui, r, "Codec");
        let labels: Vec<String> = codecs.iter().map(|c| c.label()).collect();
        let f = font(12.5, Weight::Regular);
        let w = (labels
            .iter()
            .map(|l| text_width(ui, l, &f))
            .fold(0.0, f32::max)
            + 34.0)
            .clamp(DROPDOWN_LIST_W, 190.0);
        let rect = Rect::from_min_size(
            pos2(r.right() - 10.0 - w, r.center().y - 13.0),
            vec2(w, 26.0),
        );
        let current = codecs.iter().position(|c| c.codec == render.codec);
        widgets::dropdown(
            &mut self.render_select_open,
            ui,
            rect,
            "render-codec",
            &labels,
            current,
            true,
        )
        .map(|i| RenderAction::Codec(codecs[i].codec))
    }

    pub(super) fn rendering_tab(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let render = &cx.view.render;
        let (x, w) = (cx.left + 10.0, cx.width - 20.0);
        let encodes = render.codecs.as_ref().is_none_or(|c| !c.is_empty());
        if render.codecs.is_none() || !encodes {
            actions.push(Action::Render(RenderAction::ProbeCodecs));
        }
        let mut push = |action| actions.push(Action::Render(action));
        cx.heading(ui, y, "Queue");
        if !encodes {
            let text = crate::platform::no_codecs_found();
            *y += hint(ui, pos2(x, *y), w, text, ERROR) + 8.0;
        } else if render.jobs.is_empty() {
            *y += hint(ui, pos2(x, *y), w, EMPTY, style::DIM) + 8.0;
        }
        for job in &render.jobs {
            if let Some(action) = job_row(ui, y, x, w, job) {
                push(action);
            }
        }
        if encodes && !render.can_add {
            *y += hint(ui, pos2(x, *y + 4.0), w, NO_REPLAY, style::FAINT) + 8.0;
        }
        let waiting = render.jobs.iter().any(|j| j.status == Status::Waiting);
        let finished = render
            .jobs
            .iter()
            .any(|j| matches!(j.status, Status::Done | Status::Failed(_)));
        let mut bx = x;
        let mut buttons = Vec::new();
        if encodes && render.can_add {
            buttons.push(("Add this replay", true, "add", RenderAction::Add));
        }
        if render.running {
            buttons.push(("Pause", false, "pause", RenderAction::Pause));
        } else if waiting {
            buttons.push(("Start", false, "start", RenderAction::Start));
        }
        if finished {
            buttons.push((
                "Clear finished",
                false,
                "clear",
                RenderAction::ClearFinished,
            ));
        }
        for (label, accent, name, action) in &buttons {
            let (bw, clicked) = button(ui, bx, *y + 4.0, label, *accent, name);
            if clicked {
                push(*action);
            }
            bx += bw + 8.0;
        }
        if !buttons.is_empty() {
            *y += 42.0;
        }

        cx.heading(ui, y, "Video");
        let heights: Vec<String> = HEIGHTS.iter().map(|h| height_label(*h)).collect();
        let heights: Vec<&str> = heights.iter().map(String::as_str).collect();
        let chosen = HEIGHTS
            .iter()
            .position(|h| *h == render.height)
            .unwrap_or(1);
        if let Some(i) = choice_row(ui, y, cx, "Resolution", &heights, chosen, "height") {
            push(RenderAction::Height(HEIGHTS[i]));
        }
        let rates: Vec<String> = FRAME_RATES.iter().map(|f| format!("{f} fps")).collect();
        let rates: Vec<&str> = rates.iter().map(String::as_str).collect();
        let chosen = FRAME_RATES
            .iter()
            .position(|f| *f == render.fps)
            .unwrap_or(1);
        if let Some(i) = choice_row(ui, y, cx, "Frame rate", &rates, chosen, "fps") {
            push(RenderAction::Fps(FRAME_RATES[i]));
        }
        if let Some(action) = self.codec_row(ui, y, cx, render) {
            push(action);
        }
        let qualities: Vec<&str> = Quality::ALL.iter().map(|q| q.label()).collect();
        let chosen = Quality::ALL
            .iter()
            .position(|q| *q == render.quality)
            .unwrap_or(1);
        if let Some(i) = choice_row(ui, y, cx, "Quality", &qualities, chosen, "quality") {
            push(RenderAction::Quality(Quality::ALL[i]));
        }
        if let Some(kbps) = bitrate_row(ui, y, cx, render) {
            push(RenderAction::Bitrate(kbps));
        }
        let estimate = estimate_text(render.bitrate, render.seconds);
        let estimate_h = hint(ui, pos2(x, *y), w, &estimate, style::DIM);
        widgets::probe(
            ui,
            || format!("render:estimate:{estimate}"),
            Rect::from_min_size(pos2(x, *y), vec2(w, estimate_h)),
            None,
        );
        *y += estimate_h + 4.0;
        *y += hint(ui, pos2(x, *y), w, SHAPE_NOTE, style::FAINT) + 6.0;

        cx.heading(ui, y, "Folder");
        *y += hint(ui, pos2(x, *y), w, &render.folder, style::DIM) + 8.0;
        let (bw, pick) = button(ui, x, *y, "Choose folder", false, "pick");
        if pick {
            push(RenderAction::PickFolder);
        }
        if button(ui, x + bw + 8.0, *y, "Open folder", false, "open").1 {
            push(RenderAction::OpenFolder);
        }
        *y += 40.0;
        *y += hint(ui, pos2(x, *y), w, SETTINGS_NOTE, style::FAINT) + 6.0;
    }
}
