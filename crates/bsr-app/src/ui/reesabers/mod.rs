mod browser;
mod controls;
mod covers;
mod group_settings;
mod setup;

use std::collections::HashMap;
use std::str::FromStr;
use std::time::{Duration, Instant};

use bsr_shell_reesabers::reesabers as rs;
use egui::{pos2, vec2, Color32, Id, Rect, Sense};

use crate::app::reesabers::{ReeAction, ReeView};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, section, text_width};
use crate::ui::Action;
use controls::{button, link};

const SEARCH_DELAY: Duration = Duration::from_millis(350);
const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);

#[derive(Default)]
pub struct ReeUi {
    reesabers_shown: bool,
    inner_tab_picked: bool,
    inner_tabs_frame: Option<u64>,
    browsing: bool,
    add_target_list: Option<&'static str>,
    open_group: Option<(&'static str, usize)>,
    search: String,
    search_typed_at: Option<Instant>,
    typed_numbers: HashMap<String, String>,
    scroll_to_cards: bool,
    covers: HashMap<String, Option<egui::TextureHandle>>,
}

/// The ui-script's `ree:` step: `inner:settings|reesabers`, `browse`, `cards`, `setup` or `group:<list>:<index>`.
#[derive(Clone)]
pub enum ReeScript {
    InnerTab { reesabers: bool },
    Browse,
    Cards,
    Setup,
    Group { list: String, index: Option<usize> },
}

#[derive(Debug)]
pub struct UnknownReeScript;

impl FromStr for ReeScript {
    type Err = UnknownReeScript;

    fn from_str(arg: &str) -> Result<ReeScript, UnknownReeScript> {
        let parts = arg.split(':').collect::<Vec<_>>();
        Ok(match parts.as_slice() {
            ["inner", which] => ReeScript::InnerTab {
                reesabers: *which == "reesabers",
            },
            ["browse"] => ReeScript::Browse,
            ["cards"] => ReeScript::Cards,
            ["setup"] => ReeScript::Setup,
            ["group", list, index] => ReeScript::Group {
                list: (*list).to_owned(),
                index: index.parse().ok(),
            },
            _ => return Err(UnknownReeScript),
        })
    }
}

impl ReeUi {
    pub fn script(&mut self, script: ReeScript) {
        match script {
            ReeScript::InnerTab { reesabers } => {
                self.reesabers_shown = reesabers;
                self.inner_tab_picked = true;
                return;
            }
            ReeScript::Browse => self.browsing = true,
            ReeScript::Cards => {
                self.browsing = true;
                self.scroll_to_cards = true;
            }
            ReeScript::Setup => self.browsing = false,
            ReeScript::Group { list, index } => {
                self.browsing = false;
                self.open_group = rs::list_of(&list).zip(index).map(|(l, i)| (l.key, i));
            }
        }
        self.reesabers_shown = true;
    }

    pub(in crate::ui) fn inner_tabs(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        left: f32,
        v: &ReeView,
    ) -> bool {
        let frame = ui.ctx().cumulative_frame_nr();
        let showing = self.inner_tabs_frame.is_some_and(|f| f + 1 >= frame);
        self.inner_tabs_frame = Some(frame);
        if !self.inner_tab_picked && !showing && (v.link.is_some() || v.player_drawn) {
            self.reesabers_shown = true;
        }
        let (r, c) = widgets::segmented(
            ui,
            pos2(left + 10.0, *y),
            Id::unique("sabers-inner"),
            &["Saber settings", "ReeSabers"],
            usize::from(self.reesabers_shown),
            true,
            12.0,
        );
        if let Some(i) = c {
            self.inner_tab_picked = true;
            if self.reesabers_shown != (i == 1) {
                self.reesabers_shown = i == 1;
                ui.scroll_to_rect(r, Some(egui::Align::TOP));
            }
        }
        *y = r.bottom() + 2.0;
        self.reesabers_shown
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::ui) fn tab(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        left: f32,
        width: f32,
        v: &ReeView,
        actions: &mut Vec<Action>,
    ) {
        let x = left + 10.0;
        let w = width - 20.0;
        *y += 6.0;
        if !v.available {
            let h = hint(
                ui,
                pos2(x, *y),
                w,
                "ReeSabers isn't available in this build.",
                style::FAINT,
            );
            widgets::probe(
                ui,
                || "ree:unavailable".into(),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                None,
            );
            *y += h + 8.0;
            return;
        }
        let h = hint(ui, pos2(x, *y), w, &v.status, style::DIM);
        widgets::probe(
            ui,
            || {
                format!(
                    "ree:status:{}",
                    v.status.chars().take(80).collect::<String>()
                )
            },
            Rect::from_min_size(pos2(x, *y), vec2(w, h)),
            None,
        );
        *y += h + 4.0;
        if !v.error.is_empty() {
            let h = hint(ui, pos2(x, *y), w, &v.error, ERROR);
            widgets::probe(
                ui,
                || format!("ree:error:{}", v.error.chars().take(80).collect::<String>()),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                Some(true),
            );
            *y += h + 4.0;
        }
        if !v.note.is_empty() {
            *y += hint(ui, pos2(x, *y), w, &v.note, style::FAINT) + 4.0;
        }
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        widgets::row(ui, r, "Show");
        let _ = ui
            .interact(r, Id::unique("ree-show-row"), Sense::hover())
            .on_hover_text(
                "Whose ReeSabers setup shows: the replay player's (else yours), yours, or none.",
            );
        let labels: Vec<&str> = rs::SOURCES.iter().map(|(_, l)| *l).collect();
        let chosen = rs::SOURCES
            .iter()
            .position(|(s, _)| *s == v.source)
            .unwrap_or(0);
        let seg_w = labels
            .iter()
            .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
            .sum::<f32>()
            + 6.0;
        let sr = Rect::from_min_size(
            pos2(r.right() - 10.0 - seg_w, r.center().y - 14.0),
            vec2(seg_w, 28.0),
        );
        let locked = v.link.is_some();
        let c = ui
            .scope(|ui| {
                if locked {
                    ui.multiply_opacity(0.55);
                }
                widgets::segmented(
                    ui,
                    sr.min,
                    Id::unique("ree-source"),
                    &labels,
                    chosen,
                    false,
                    12.0,
                )
                .1
            })
            .inner;
        widgets::probe(
            ui,
            || format!("ree:show:{}", v.source.key()),
            sr,
            Some(!locked),
        );
        if let (false, Some(i)) = (locked, c) {
            actions.push(Action::Ree(ReeAction::Source(rs::SOURCES[i].0)));
        }
        *y += 38.0;
        if let Some((text, keep)) = &v.link {
            let t = format!("This link sets it ({text}).");
            let h = hint(ui, pos2(x, *y), w, &t, style::FAINT);
            *y += h + 2.0;
            if *keep && link(ui, pos2(x, *y), "Keep it as mine", "keepLink").1 {
                actions.push(Action::Ree(ReeAction::KeepLink));
            }
            if *keep {
                *y += 20.0;
            }
        }
        if !v.player_line.is_empty() {
            *y += hint(ui, pos2(x, *y), w, &v.player_line, style::FAINT) + 2.0;
            if v.player_copy {
                if link(ui, pos2(x, *y), "Copy to mine", "copyPlayer").1 {
                    actions.push(Action::Ree(ReeAction::CopyPlayer));
                }
                *y += 20.0;
            }
        }
        *y += 4.0;
        let (_, c) = widgets::segmented(
            ui,
            pos2(x, *y),
            Id::unique("ree-views"),
            &["My setup", "Browse presets"],
            usize::from(self.browsing),
            false,
            12.0,
        );
        if let Some(i) = c {
            self.browsing = i == 1;
            self.add_target_list = None;
        }
        *y += 38.0;
        if self.browsing {
            self.browser(ui, icons, open, y, x, w, v, actions);
        } else {
            self.setup(ui, icons, open, y, x, w, v, actions);
        }
        *y += 10.0;
        section(ui, pos2(x, *y), "BeatLeader profile");
        *y += 22.0;
        *y += hint(ui, pos2(x, *y), w, "The app has no login yet: Save to my profile opens the page with your setup, where your BeatLeader login keeps it. Supporters' saved setups show on their replays.", style::FAINT) + 6.0;
        if button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::FileExport),
            "Save to my profile",
            "saveOnWeb",
            !v.mine.is_empty(),
        )
        .1
        {
            actions.push(Action::Ree(ReeAction::SaveOnWeb));
        }
        *y += 38.0;
        if let Some((text, error)) = &v.message {
            let h = hint(
                ui,
                pos2(x, *y),
                w,
                text,
                if *error { ERROR } else { style::DIM },
            );
            widgets::probe(
                ui,
                || "ree:message".into(),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                Some(*error),
            );
            *y += h + 6.0;
        }
    }
}
