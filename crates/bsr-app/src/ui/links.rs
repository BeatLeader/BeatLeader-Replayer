//! The file types and the app's links: the start page's one-time card (Windows, Linux: no installer, so the app asks
//! before it registers anything) and the Files tab's "Files and links" section.

use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::style::{self, font, Weight};
use super::widgets::{self, glass, hint, pill, switch, text_width};
use super::{Action, Ui, View};
use crate::app::links_app::AssocAction;

#[derive(Clone, Debug, Default)]
pub struct AssocView {
    pub ask: bool,
    pub state: Option<std::sync::Arc<crate::assoc::State>>,
    pub busy: bool,
    pub message: String,
    pub bplist: bool,
}

/// The card's height (the start page's list ends above it).
pub const CARD_H: f32 = 104.0;

impl Ui {
    pub(super) fn consent_card(
        &mut self,
        ctx: &egui::Context,
        rect: Rect,
        actions: &mut Vec<Action>,
    ) {
        egui::Area::new(Id::unique("assoc-card")).fixed_pos(rect.min).order(egui::Order::Foreground).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            glass(ui, r, style::RADIUS, style::PANEL);
            self.icons.paint(ui, "link", Rect::from_min_size(pos2(r.left() + 18.0, r.top() + 18.0), vec2(16.0, 16.0)), style::ACCENT);
            let tw = r.width() - 18.0 - 16.0 - 10.0 - 18.0;
            ui.painter().text(pos2(r.left() + 44.0, r.top() + 26.0), Align2::LEFT_CENTER, "Open .bsor replays, .bsorlist replay playlists and BeatLeader app links with BeatLeader Replays?", font(13.5, Weight::Semibold), style::TEXT);
            hint(ui, pos2(r.left() + 44.0, r.top() + 40.0), tw, "For your user only; .bplist playlists only in Open with. The Files tab's Files and links section removes it again.", style::DIM);
            let f = font(13.0, Weight::Semibold);
            let mut x = r.left() + 44.0;
            for (i, label) in ["Yes", "Not now", "Don't ask again"].into_iter().enumerate() {
                let bw = text_width(ui, label, &f) + 28.0;
                let br = Rect::from_min_size(pos2(x, r.bottom() - 14.0 - 30.0), vec2(bw, 30.0));
                let resp = pill(ui, br, Id::unique("assoc-card-btn").with(i), label, i == 0, 13.0);
                widgets::probe(ui, || format!("assoc:card:{i}"), br, None);
                if widgets::activated(&resp) {
                    actions.push(Action::Assoc(AssocAction::Consent(i as u8)));
                }
                x += bw + 8.0;
            }
        });
    }

    pub(super) fn files_links(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let x = left + 10.0;
        let w = width - 20.0;
        *y += 10.0;
        widgets::section(ui, pos2(x, *y), "Files and links");
        *y += 22.0;
        let a = &view.assoc;
        let Some(s) = a.state.clone() else {
            if !a.busy {
                actions.push(Action::Assoc(AssocAction::Refresh));
            }
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                "Checking which app opens .bsor files and links…",
                style::FAINT,
            ) + 6.0;
            return;
        };
        let f = font(13.0, Weight::Regular);
        for row in &s.rows {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, 26.0));
            ui.painter().text(
                pos2(r.left(), r.center().y),
                Align2::LEFT_CENTER,
                row.what,
                font(13.0, Weight::Semibold),
                style::TEXT,
            );
            ui.painter().text(
                pos2(r.left() + 90.0, r.center().y),
                Align2::LEFT_CENTER,
                widgets::ellipsize(ui, &row.state, &f, w - 90.0),
                f.clone(),
                if row.here { style::TEXT } else { style::DIM },
            );
            widgets::probe(ui, || format!("assoc:row:{}", row.what), r, Some(row.here));
            *y += 26.0;
        }
        *y += 6.0;
        let button =
            |ui: &egui::Ui, x: f32, y: f32, label: &str, id: &str, tip: &str| -> (f32, bool) {
                let bf = font(13.0, Weight::Regular);
                let bw = text_width(ui, label, &bf) + 28.0;
                let br = Rect::from_min_size(pos2(x, y), vec2(bw, 30.0));
                let resp = pill(ui, br, Id::unique("assoc-btn").with(id), label, false, 13.0)
                    .on_hover_text(tip);
                widgets::probe(ui, || format!("assoc:{id}"), br, None);
                (bw, widgets::activated(&resp) && !a.busy)
            };
        let mut bx = x;
        if s.managed {
            let (bw, set) = button(
                ui,
                bx,
                *y,
                if s.registered && !s.other_copy {
                    "Set up again"
                } else if s.other_copy {
                    "Use this copy"
                } else {
                    "Set up"
                },
                "setup",
                "Open .bsor files, playlists and app links with this app.",
            );
            if set {
                actions.push(Action::Assoc(AssocAction::SetUp));
            }
            bx += bw + 6.0;
            if s.registered {
                let (bw, rm) = button(ui, bx, *y, "Remove", "remove", "Undo what Set up added.");
                if rm {
                    actions.push(Action::Assoc(AssocAction::Remove));
                }
                bx += bw + 6.0;
            }
        }
        let label = if cfg!(windows) {
            "Default apps…"
        } else {
            "Make default"
        };
        let tip = if cfg!(windows) {
            "Open Windows' Default apps for this app."
        } else {
            "Make this app the default for .bsor, playlists and links."
        };
        if s.registered || !s.managed {
            let (_, d) = button(ui, bx, *y, label, "default", tip);
            if d {
                actions.push(Action::Assoc(AssocAction::MakeDefault));
            }
        }
        *y += 38.0;
        // On Linux .bplist's default too, off unless ticked (BSManager and the mod managers own the type).
        if cfg!(target_os = "linux") && s.managed {
            let r = Rect::from_min_size(pos2(left, *y), vec2(width, 32.0));
            ui.painter().text(
                pos2(x, r.center().y),
                Align2::LEFT_CENTER,
                "Make default sets .bplist too",
                f.clone(),
                style::TEXT,
            );
            let sr = Rect::from_min_size(
                pos2(r.right() - 10.0 - 44.0, r.center().y - 12.0),
                vec2(44.0, 24.0),
            );
            widgets::probe(ui, || "assoc:bplist".into(), sr, Some(a.bplist));
            if switch(ui, sr, Id::unique("assoc-bplist"), a.bplist).clicked() {
                actions.push(Action::Assoc(AssocAction::Bplist(!a.bplist)));
            }
            *y += 34.0;
        }
        let mut lines = Vec::new();
        if a.busy {
            lines.push("Working…".to_owned());
        }
        if !a.message.is_empty() {
            lines.push(a.message.clone());
        }
        match (&s.registered_exe, s.other_copy) {
            (Some(r), true) => lines.push(format!("Set up for another copy: {r}")),
            (Some(r), false) if s.managed => lines.push(format!("Set up for {r}")),
            _ if s.managed => lines.push(format!("This copy: {}", s.exe)),
            _ => lines.push(format!("This app: {}", s.exe)),
        }
        if !s.note.is_empty() {
            lines.push(s.note.clone());
        }
        for l in lines {
            *y += hint(ui, pos2(x, *y), w, &l, style::FAINT) + 4.0;
        }
        *y += 4.0;
    }
}
