use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_core::volume::{delay_label, volume_label, volume_levels, VolumeKey};
use bsr_shell_play::camera::CameraPreset;
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::banner;
use super::colors::profile_colours;
use super::panes::Special;
use super::reset::row_reset;
use super::rows::{row_tip, slider_rect, typed_rect, typed_value, PaneCtx, TYPED_VALUE_W};
use crate::platform::FileDialog;
use crate::ui::format::finite;
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, pill, range, range_row, row, segmented, text_width};
use crate::ui::{Action, NotesChoice, Ui};

/// (choice, label, title)
const NOTES_CHOICES: [(NotesChoice, &str, &str); 3] = [
    (
        NotesChoice::Cut,
        "Auto-cut",
        "Every note cut perfectly on its beat",
    ),
    (
        NotesChoice::Pass,
        "Pass-through",
        "The notes fly past untouched, as misses do",
    ),
    (
        NotesChoice::Zen,
        "Zen Mode",
        "Hides notes, bombs, chains, arcs, and walls to show only the light show",
    ),
];
const CINEMA_OFFSET_STEPS: [(&str, f64); 7] = [
    ("−1 s", -1000.0),
    ("−100", -100.0),
    ("−20", -20.0),
    ("Reset", 0.0),
    ("+20", 20.0),
    ("+100", 100.0),
    ("+1 s", 1000.0),
];
/// (key, label, title)
pub(super) const VOLUME_ROWS: [(&str, &str, &str); 5] = [
    (
        "volumeMixed",
        "Volume popover",
        "The bar's volume: the master alone, or the master, its parts and the delay.",
    ),
    (
        "volume",
        "Master",
        "Everything you hear: music and hit sounds (\u{2191} / \u{2193}, M mutes)",
    ),
    (
        "musicMix",
        "Music",
        "The music, relative to the master (100%: the master's level)",
    ),
    (
        "hitSoundMix",
        "Hit sounds",
        "The hit sounds, relative to the master (100%: the master's level)",
    ),
    (
        "soundDelay",
        "Sound delay",
        "How far the picture runs ahead of the sound.",
    ),
];
const CUSTOM_SOUND_TIP: &str = "A sound file (.mp3, .wav, .ogg) with its hit at 0.185 s.";

fn text_button(ui: &egui::Ui, x: f32, y: f32, id: Id, label: &str) -> (f32, bool) {
    let bw = text_width(ui, label, &font(13.0, Weight::Regular)) + 28.0;
    let response = pill(
        ui,
        Rect::from_min_size(pos2(x, y), vec2(bw, 30.0)),
        id,
        label,
        false,
        13.0,
    );
    (bw, widgets::activated(&response))
}

impl Ui {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn special(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        special: Special,
        cx: PaneCtx,
        shown_rows: &dyn Fn(usize) -> bool,
        actions: &mut Vec<Action>,
    ) {
        match special {
            Special::MapViewNotes => {
                if cx.view.preview {
                    notes_choice(ui, y, cx, actions);
                }
            }
            Special::MapViewFolder => self.my_maps_folder(ui, y, cx, actions),
            Special::CameraModes => camera_modes(ui, y, cx, actions),
            Special::FreeCameraPose => self.free_camera_pose(ui, y, cx, shown_rows, actions),
            Special::AudioVolume => self.volume_rows(ui, y, cx, shown_rows, actions),
            Special::CinemaOffset => self.cinema_offset_row(ui, y, cx, actions),
            Special::AudioCustomSound => {
                if cx.s.is("hitSoundChoice", "custom") {
                    custom_sound_row(ui, y, cx, actions);
                }
            }
            Special::ColorsScheme => self.scheme_colours(ui, y, cx, actions),
            Special::ColorsProfile => profile_colours(ui, y, cx, actions),
            Special::ColorsReset => self.reset_colours_button(ui, y, cx, actions),
            Special::EnvironmentParts => super::env_parts::environment_parts(ui, y, cx, actions),
            Special::CustomModel { kind, text } => {
                self.custom_model(ui, y, cx, kind, text, actions)
            }
        }
    }

    pub(super) fn cinema_status(&self, ui: &egui::Ui, y: &mut f32, cx: PaneCtx) {
        if let Some(c) = cx.view.cinema.as_ref().filter(|c| !c.status.is_empty()) {
            cx.status_hint(ui, y, &c.status, "cinema:status");
        }
    }

    fn cinema_offset_row(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let (left, width) = (cx.left, cx.width);
        let c = cx.view.cinema.clone().unwrap_or_default();
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        *y += 38.0;
        let lr = row(ui, r, "Video offset");
        let field = typed_rect(r);
        let note_room = field.left() - 12.0 - (lr.right() + 12.0);
        ui.painter().text(
            pos2(field.left() - 8.0, r.center().y),
            Align2::RIGHT_CENTER,
            widgets::ellipsize(ui, &c.offset_note, &font(12.0, Weight::Regular), note_room),
            font(12.0, Weight::Regular),
            style::DIM,
        );
        let shown = js_number(c.offset_ms);
        if let Some(ms) = typed_value(
            ui,
            r,
            Id::unique("cinema-offset-typed"),
            Some(&shown),
            "ms",
            true,
        ) {
            actions.push(Action::CinemaTotalOffset(ms));
        }
        widgets::probe(
            ui,
            || format!("cinema:offset:{shown}:{}", c.offset_note),
            r,
            None,
        );
        widgets::probe(ui, || "typed:cinemaOffset".to_owned(), field, None);
        let labels: Vec<&str> = CINEMA_OFFSET_STEPS.iter().map(|s| s.0).collect();
        let (seg, clicked) = widgets::segmented_wrap(
            ui,
            pos2(left + 10.0, *y),
            Id::unique("cinema-offset"),
            &labels,
            usize::MAX,
            false,
            12.0,
            width - 20.0,
        );
        if let Some(i) = clicked {
            actions.push(Action::CinemaOffset(CINEMA_OFFSET_STEPS[i].1));
        }
        *y = seg.bottom() + 8.0;
    }

    fn my_maps_folder(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let watch = if cx.view.local {
            "This map's folder is watched."
        } else {
            "Open one of your own maps to reload it here on each save."
        };
        *y += hint(
            ui,
            pos2(cx.left + 10.0, *y),
            cx.width - 20.0,
            watch,
            style::FAINT,
        ) + 6.0;
        if text_button(
            ui,
            cx.left + 10.0,
            *y,
            Id::unique("my-maps-button"),
            "My maps…",
        )
        .1
        {
            self.settings_open = false;
            self.open_box = true;
            self.open_maps = true;
            actions.push(Action::MapsLocal(true));
        }
        *y += 38.0;
    }

    fn volume_rows(
        &self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        shown_rows: &dyn Fn(usize) -> bool,
        actions: &mut Vec<Action>,
    ) {
        let s = cx.s;
        let levels = volume_levels(s);
        if shown_rows(0) {
            self.volume_mode_row(ui, y, cx, actions);
        }
        for (k, volume, value) in [
            (1, VolumeKey::Master, levels.master),
            (2, VolumeKey::Music, levels.music),
            (3, VolumeKey::HitSounds, levels.hits),
        ] {
            if !shown_rows(k) {
                continue;
            }
            let (key, label, tip) = VOLUME_ROWS[k];
            let r = cx.row_rect(y);
            row_tip(ui, r, Id::unique("volume-row").with(key), tip);
            let (lr, sw) = range_row(ui, r, label, TYPED_VALUE_W);
            // A map's request may hold the hit sounds' part (_sfxVolume).
            let locked = self.held(ui, s, key, lr);
            if !locked {
                row_reset(ui, lr, &[key], s, actions);
            }
            let shown = volume_label(value);
            let typed = typed_value(
                ui,
                r,
                Id::unique("audio-typed").with(key),
                Some(shown.trim_end_matches('%')),
                "%",
                !locked,
            );
            widgets::probe(ui, || format!("typed:{key}"), typed_rect(r), None);
            let sr = slider_rect(r, sw, TYPED_VALUE_W);
            widgets::probe(ui, || format!("range:{key}"), sr, None);
            let moved = range(
                ui,
                sr,
                Id::unique("audio").with(key),
                value,
                0.0,
                1.0,
                0.005,
            );
            if locked {
                banner::dim(ui, sr);
                banner::dim(ui, typed_rect(r));
            } else if let Some(x) = moved.or(typed.map(|v| (v / 100.0).clamp(0.0, 1.0))) {
                actions.push(Action::Volume(volume, x));
            }
        }
        if shown_rows(4) {
            sound_delay_row(ui, y, cx, actions);
        }
    }

    fn volume_mode_row(&self, ui: &egui::Ui, y: &mut f32, cx: PaneCtx, actions: &mut Vec<Action>) {
        let s = cx.s;
        let (key, label, tip) = VOLUME_ROWS[0];
        let r = cx.row_rect(y);
        row_tip(ui, r, Id::unique("volume-row").with(key), tip);
        let lr = row(ui, r, label);
        row_reset(ui, lr, &[key], s, actions);
        let labels = ["Simple", "Mixer"];
        let seg_w = labels
            .iter()
            .map(|l| text_width(ui, l, &font(13.0, Weight::Semibold)) + 24.0)
            .sum::<f32>()
            + 6.0;
        let (_, clicked) = segmented(
            ui,
            pos2(r.right() - 10.0 - seg_w, r.center().y - 16.0),
            Id::unique("volume-mode-tab"),
            &labels,
            s.truthy("volumeMixed") as usize,
            false,
            13.0,
        );
        if let Some(i) = clicked {
            actions.push(Action::Set("volumeMixed".into(), Json::Bool(i == 1)));
        }
    }
}

fn sound_delay_row(ui: &mut egui::Ui, y: &mut f32, cx: PaneCtx, actions: &mut Vec<Action>) {
    let s = cx.s;
    let (key, label, tip) = VOLUME_ROWS[4];
    let r = cx.row_rect(y);
    row_tip(ui, r, Id::unique("volume-row").with(key), tip);
    let (lr, sw) = range_row(ui, r, label, TYPED_VALUE_W);
    row_reset(ui, lr, &[key], s, actions);
    let delay = finite(s.num(key));
    let shown = delay_label(delay);
    let typed = typed_value(
        ui,
        r,
        Id::unique("audio-delay-typed"),
        Some(shown.trim_end_matches('s')),
        "s",
        true,
    );
    widgets::probe(ui, || "typed:soundDelay".to_owned(), typed_rect(r), None);
    let sr = slider_rect(r, sw, TYPED_VALUE_W);
    let moved = range(ui, sr, Id::unique("audio-delay"), delay, -1.0, 1.0, 0.01);
    if let Some(v) = moved.or(typed.map(|v| v.clamp(-1.0, 1.0))) {
        actions.push(Action::Set(key.into(), Json::Num(v)));
    }
}

fn notes_choice(ui: &egui::Ui, y: &mut f32, cx: PaneCtx, actions: &mut Vec<Action>) {
    let view = cx.view;
    let r = cx.row_rect(y);
    let _ = ui
        .interact(r, Id::unique("notes-row"), Sense::hover())
        .on_hover_text("Cut every note, let them fly past, or hide them (Zen Mode).");
    row(ui, r, "Notes");
    let f = font(13.0, Weight::Semibold);
    let widths: Vec<f32> = NOTES_CHOICES
        .iter()
        .map(|c| text_width(ui, c.1, &f) + 24.0)
        .collect();
    let seg_w = widths.iter().sum::<f32>() + 6.0;
    let fits = 10.0 + text_width(ui, "Notes", &font(13.0, Weight::Regular)) + 12.0 + seg_w + 10.0
        <= r.width();
    let line = if fits { r } else { cx.row_rect(y) };
    let at = if fits {
        pos2(r.right() - 10.0 - seg_w, r.center().y - 16.0)
    } else {
        pos2(line.left() + 10.0, line.center().y - 16.0)
    };
    let mut x = at.x + 3.0;
    for (k, c) in NOTES_CHOICES.iter().enumerate() {
        let br = Rect::from_min_size(pos2(x, line.center().y - 14.0), vec2(widths[k], 28.0));
        let _ = ui
            .interact(br, Id::unique("notes-tip").with(k), Sense::hover())
            .on_hover_text(c.2);
        widgets::probe(
            ui,
            || format!("notes:{}", c.0.id()),
            br,
            Some(view.notes == c.0),
        );
        x += widths[k];
    }
    let chosen = NOTES_CHOICES
        .iter()
        .position(|c| c.0 == view.notes)
        .unwrap_or(0);
    let labels: Vec<&str> = NOTES_CHOICES.iter().map(|c| c.1).collect();
    let (seg, clicked) = widgets::segmented_wrap(
        ui,
        at,
        Id::unique("notes"),
        &labels,
        chosen,
        true,
        13.0,
        if fits {
            f32::INFINITY
        } else {
            line.width() - 20.0
        },
    );
    *y = y.max(seg.bottom() + 4.0);
    if let Some(i) = clicked {
        actions.push(Action::Notes(NOTES_CHOICES[i].0));
    }
}

fn camera_modes(ui: &egui::Ui, y: &mut f32, cx: PaneCtx, actions: &mut Vec<Action>) {
    let view = cx.view;
    let second = if view.preview {
        "Player"
    } else {
        "First person"
    };
    let (seg, clicked) = segmented(
        ui,
        pos2(cx.left + 10.0, *y),
        Id::unique("camera-mode"),
        &["Free camera", second],
        view.pov as usize,
        false,
        13.0,
    );
    if let Some(i) = clicked {
        actions.push(Action::Pov(i == 1));
    }
    *y = seg.bottom() + 8.0;
    let mut x = cx.left + 10.0;
    for (label, which) in [
        ("< Left", CameraPreset::Left),
        ("Center", CameraPreset::Center),
        ("Right >", CameraPreset::Right),
    ] {
        let (bw, clicked) =
            text_button(ui, x, *y, Id::unique("preset").with(which.as_str()), label);
        if clicked {
            actions.push(Action::CameraPreset(which));
        }
        x += bw + 6.0;
    }
    *y += 36.0;
    x = cx.left + 10.0;
    for (label, action) in [
        ("Save", Action::CameraSave),
        ("Restore", Action::CameraRestore),
    ] {
        let (bw, clicked) = text_button(ui, x, *y, Id::unique("camera").with(label), label);
        if clicked {
            actions.push(action);
        }
        x += bw + 6.0;
    }
    *y += 38.0;
}

fn custom_sound_row(ui: &egui::Ui, y: &mut f32, cx: PaneCtx, actions: &mut Vec<Action>) {
    let s = cx.s;
    let r = cx.row_rect(y);
    row(ui, r, "Custom sound");
    let stored = s
        .get("hitSound")
        .and_then(Json::as_str)
        .is_some_and(|b| !b.is_empty());
    let name = s
        .get("hitsoundName")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_owned();
    let mut label = if stored && !name.is_empty() {
        name
    } else {
        "Choose file".to_owned()
    };
    let f = font(13.0, Weight::Regular);
    let room = cx.width * 0.6 - 28.0;
    if text_width(ui, &label, &f) > room {
        while !label.is_empty() && text_width(ui, &format!("{label}…"), &f) > room {
            label.pop();
        }
        label.push('…');
    }
    let bw = text_width(ui, &label, &f) + 28.0;
    let br = Rect::from_min_size(
        pos2(r.right() - 10.0 - bw, r.center().y - 15.0),
        vec2(bw, 30.0),
    );
    let clicked = widgets::activated(
        &pill(ui, br, Id::unique("hit-sound-file"), &label, false, 13.0)
            .on_hover_text(CUSTOM_SOUND_TIP),
    );
    widgets::probe(ui, || "button:hitSoundFile".into(), br, None);
    if clicked {
        actions.push(Action::FileDialog(FileDialog::HitSound));
    }
}
