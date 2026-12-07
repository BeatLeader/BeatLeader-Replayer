use bsr_shell_reesabers::{self as rs, ProfileLoad};
use egui::pos2;

use super::controls::button;
use crate::app::account::AccountAction;
use crate::app::reesabers::{ProfileUser, ProfileView, ReeAction};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style;
use crate::ui::widgets::hint;
use crate::ui::Action;

/// The page's "BeatLeader profile" box, without its title and message.
#[allow(clippy::too_many_arguments)]
pub(super) fn profile_box(
    ui: &egui::Ui,
    icons: &mut Icons,
    y: &mut f32,
    x: f32,
    w: f32,
    profile: &ProfileView,
    actions: &mut Vec<Action>,
) {
    let supporter = match profile.user {
        ProfileUser::Checking => {
            *y += hint(ui, pos2(x, *y), w, "Checking your login...", style::FAINT) + 6.0;
            return;
        }
        ProfileUser::LoggedOut => {
            let text = "Log in on BeatLeader to keep your setup in your profile. Supporters' saved setups show on their replays.";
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
        ProfileUser::LoggedIn { supporter } => supporter,
    };
    let text = rs::profile_line(profile.setup.as_ref(), supporter);
    *y += hint(ui, pos2(x, *y), w, &text, style::FAINT) + 6.0;
    let has_setup = matches!(profile.setup, Some(ProfileLoad::Setup(_)));
    let buttons = [
        (
            Icon::FileExport,
            "Save to my profile",
            "saveProfile",
            supporter,
            ReeAction::SaveProfile,
        ),
        (
            Icon::FileImport,
            "Load from my profile",
            "loadProfile",
            has_setup,
            ReeAction::LoadProfile,
        ),
        (
            Icon::TrashCan,
            "Remove",
            "removeProfile",
            has_setup,
            ReeAction::RemoveProfile,
        ),
    ];
    let mut bx = x;
    for (icon, label, id, enabled, action) in buttons {
        let (rect, clicked) = button(ui, icons, bx, *y, Some(icon), label, id, enabled);
        if clicked {
            actions.push(Action::Ree(action));
        }
        bx = rect.right() + 8.0;
    }
    *y += 38.0;
}
