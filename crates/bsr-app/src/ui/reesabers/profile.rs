use bsr_shell_reesabers::{self as rs, ProfileLoad};
use egui::{pos2, Id, Sense};

use super::controls::button;
use crate::app::account::AccountAction;
use crate::app::reesabers::{ProfileUser, ProfileView, ReeAction};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style;
use crate::ui::widgets::hint;
use crate::ui::Action;

/// The "BeatLeader profile" box, without its title and message.
#[allow(clippy::too_many_arguments)]
pub(super) fn profile_box(
    ui: &egui::Ui,
    icons: &mut Icons,
    y: &mut f32,
    x: f32,
    w: f32,
    profile: &ProfileView,
    local_notice: Option<&str>,
    actions: &mut Vec<Action>,
) {
    let (supporter, status_line) = match &profile.user {
        ProfileUser::Checking => {
            *y += hint(ui, pos2(x, *y), w, "Checking your login...", style::FAINT) + 6.0;
            return;
        }
        ProfileUser::LoggedOut => {
            let text = "Not logged in. Log in on beatleader.com to keep your setup in your profile (Patreon Tipper or higher).";
            *y += hint(ui, pos2(x, *y), w, text, style::FAINT) + 6.0;
            if button(
                ui,
                icons,
                x,
                *y,
                Some(Icon::User),
                "Log in with BeatLeader",
                "login",
                true,
            )
            .1
            {
                actions.push(Action::Account(AccountAction::LogIn));
            }
            *y += 38.0;
            return;
        }
        ProfileUser::LoggedIn {
            supporter,
            name,
            role,
        } => {
            let roles: Vec<&str> = role
                .split(',')
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .collect();
            let role_text = if roles.is_empty() {
                "none".to_owned()
            } else {
                roles.join(", ")
            };
            let line = if name.is_empty() {
                format!("Logged in (role: {role_text}).")
            } else {
                format!("Logged in as {name} (role: {role_text}).")
            };
            (*supporter, line)
        }
    };
    *y += hint(ui, pos2(x, *y), w, &status_line, style::FAINT) + 4.0;
    let text = rs::profile_line(profile.setup.as_ref(), supporter);
    *y += hint(ui, pos2(x, *y), w, &text, style::FAINT) + 6.0;
    let has_setup = matches!(profile.setup, Some(ProfileLoad::Setup(_)));
    let save_tip = match local_notice {
        _ if !supporter => "Requires a BeatLeader Patreon role (Tipper or higher).",
        Some(notice) => notice,
        None => "Save your setup to your BeatLeader profile.",
    };
    let buttons = [
        (
            Icon::FileExport,
            "Save to my profile",
            "saveProfile",
            supporter && local_notice.is_none(),
            ReeAction::SaveProfile,
            Some(save_tip),
        ),
        (
            Icon::FileImport,
            "Load from my profile",
            "loadProfile",
            has_setup && supporter,
            ReeAction::LoadProfile,
            (!supporter).then_some("Requires a BeatLeader Patreon role (Tipper or higher)."),
        ),
        (
            Icon::TrashCan,
            "Remove",
            "removeProfile",
            has_setup,
            ReeAction::RemoveProfile,
            None,
        ),
    ];
    let mut button_x = x;
    for (icon, label, id, enabled, action, tip) in buttons {
        let (rect, clicked) = button(ui, icons, button_x, *y, Some(icon), label, id, enabled);
        if let Some(tip) = tip {
            let _ = ui
                .interact(rect, Id::unique(("ree-profile-tip", id)), Sense::hover())
                .on_hover_text(tip);
        }
        if clicked {
            actions.push(Action::Ree(action));
        }
        button_x = rect.right() + 8.0;
    }
    *y += 38.0;
}
