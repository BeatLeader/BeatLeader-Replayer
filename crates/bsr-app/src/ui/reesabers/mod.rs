mod browser;
mod controls;
mod covers;
mod effects;
mod group_settings;
mod local;
mod profile;
mod setup;

use std::collections::HashMap;
use std::str::FromStr;
use std::time::{Duration, Instant};

use bsr_shell_reesabers as rs;
use egui::{pos2, vec2, Color32, Id, Rect, Sense};

use crate::app::reesabers::{ProfileUser, ReeAction, ReeView, Scope};
use crate::ui::icons::Icons;
use crate::ui::settings::SubTab;
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, section, text_width, Segments};
use crate::ui::Action;
use controls::link_unless;

const SEARCH_DELAY: Duration = Duration::from_millis(350);
const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
const LOCAL_NOTICE: Color32 = Color32::from_rgb(0xff, 0xc4, 0x6b);

/// A tab's own: its view (setup or browser) and its browser's search.
#[derive(Default)]
struct ScopeUi {
    browsing: bool,
    add_target_list: Option<&'static str>,
    search: String,
    search_typed_at: Option<Instant>,
    scroll_to_cards: bool,
}

#[derive(Default)]
pub struct ReeUi {
    scopes: [ScopeUi; 2],
    open_group: Option<(&'static str, usize)>,
    /// The list whose copy from the other hand waits for its confirmation.
    confirm_copy: Option<&'static str>,
    /// The local presets' URL field, and the adds it has seen (an add clears it).
    local_url: String,
    local_added_seen: u64,
    typed_numbers: HashMap<String, String>,
    covers: HashMap<String, Option<egui::TextureHandle>>,
}

/// The ui-script's `ree:` step: `inner:settings|reesabers|custom` (the shown tab's sub-tab, else the Sabers tab's),
/// `browse`, `cards`, `setup` or `group:<list>:<index>` (in the shown tab's ReeSabers, else the Sabers tab's).
#[derive(Clone)]
pub enum ReeScript {
    InnerTab(SubTab),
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
            ["inner", which] => ReeScript::InnerTab(which.parse().map_err(|_| UnknownReeScript)?),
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
    /// A step for a tab's ReeSabers (`InnerTab` is the settings panel's).
    pub(in crate::ui) fn script(&mut self, script: ReeScript, scope: Scope) {
        let s = &mut self.scopes[scope.index()];
        match script {
            ReeScript::InnerTab(_) => {}
            ReeScript::Browse => s.browsing = true,
            ReeScript::Cards => {
                s.browsing = true;
                s.scroll_to_cards = true;
            }
            ReeScript::Setup => s.browsing = false,
            ReeScript::Group { list, index } => {
                s.browsing = false;
                self.open_group = rs::list_of(&list).zip(index).map(|(l, i)| (l.key, i));
            }
        }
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
        scope: Scope,
        actions: &mut Vec<Action>,
    ) {
        let x = left + 10.0;
        let sv = v.scope(scope);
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
        let has_access = matches!(
            v.profile.user,
            ProfileUser::LoggedIn {
                supporter: true,
                ..
            }
        );
        let draw_profile =
            |ui: &egui::Ui, y: &mut f32, icons: &mut Icons, actions: &mut Vec<Action>| {
                section(ui, pos2(x, *y), "BeatLeader profile");
                *y += 22.0;
                let notice = v.local_notice.as_deref();
                profile::profile_box(ui, icons, y, x, w, &v.profile, notice, actions);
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
            };
        if !has_access {
            draw_profile(ui, y, icons, actions);
            *y += 8.0;
        }
        let h = hint(ui, pos2(x, *y), w, &sv.status, style::DIM);
        widgets::probe(
            ui,
            || {
                format!(
                    "ree:status:{}",
                    sv.status.chars().take(80).collect::<String>()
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
        if !sv.note.is_empty() {
            *y += hint(ui, pos2(x, *y), w, &sv.note, style::FAINT) + 4.0;
        }
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        widgets::row(ui, r, "Show");
        let row = ui.interact(r, Id::unique("ree-show-row"), Sense::hover());
        let labels: Vec<&str> = rs::SOURCES.iter().map(|(_, l)| *l).collect();
        let off: Vec<Option<&str>> = rs::SOURCES
            .iter()
            .map(|(s, _)| {
                v.show
                    .player_off
                    .as_deref()
                    .filter(|_| *s == rs::Source::Player)
            })
            .collect();
        let chosen = rs::SOURCES
            .iter()
            .position(|(s, _)| *s == v.show.source)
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
        let segmented = ui
            .scope(|ui| {
                if locked {
                    ui.multiply_opacity(0.55);
                }
                widgets::segmented_off(
                    ui,
                    sr.min,
                    Id::unique("ree-source"),
                    Segments {
                        labels: &labels,
                        chosen,
                        accent: false,
                        size: 12.0,
                        max_w: f32::INFINITY,
                        off: &off,
                    },
                )
            })
            .inner;
        if !segmented.on_off {
            let _ = row
                .on_hover_text("Whose ReeSabers setup shows: the replay player's, yours, or none.");
        }
        widgets::probe(
            ui,
            || format!("ree:show:{}", v.show.source.as_str()),
            sr,
            Some(!locked),
        );
        if let (false, Some(i)) = (locked, segmented.clicked) {
            actions.push(Action::Ree(ReeAction::Source(rs::SOURCES[i].0)));
        }
        *y += 38.0;
        let refusal = v.profile.user.pick_refusal();
        if let Some((text, keep)) = &v.link {
            let t = format!("This link sets it ({text}).");
            let h = hint(ui, pos2(x, *y), w, &t, style::FAINT);
            *y += h + 2.0;
            if *keep && link_unless(ui, pos2(x, *y), "Keep it as mine", "keepLink", refusal).1 {
                actions.push(Action::Ree(ReeAction::KeepLink));
            }
            if *keep {
                *y += 20.0;
            }
        }
        if !v.player_line.is_empty() {
            *y += hint(ui, pos2(x, *y), w, &v.player_line, style::FAINT) + 2.0;
            if v.player_copy {
                if link_unless(ui, pos2(x, *y), "Copy to mine", "copyPlayer", refusal).1 {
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
            usize::from(self.scopes[scope.index()].browsing),
            false,
            12.0,
        );
        if let Some(i) = c {
            let s = &mut self.scopes[scope.index()];
            s.browsing = i == 1;
            s.add_target_list = None;
        }
        *y += 38.0;
        if self.scopes[scope.index()].browsing {
            self.browser(ui, icons, open, y, x, w, v, scope, actions);
        } else {
            self.setup(ui, icons, open, y, x, w, v, scope, actions);
        }
        *y += 10.0;
        if let Some(notice) = &v.local_notice {
            let h = hint(ui, pos2(x, *y), w, notice, LOCAL_NOTICE);
            widgets::probe(
                ui,
                || "ree:localNotice".into(),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                None,
            );
            *y += h + 8.0;
        }
        if has_access {
            draw_profile(ui, y, icons, actions);
        }
    }
}
