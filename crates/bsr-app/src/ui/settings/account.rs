use egui::{pos2, vec2, Color32, Id, Rect};

use super::rows::PaneCtx;
use crate::account::LoginPhase;
use crate::app::account::{AccountAction, AccountView};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, pill, text_width};
use crate::ui::{Action, Ui};

const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
const LOGGED_OUT: &str = "Log in with your BeatLeader account to count the replays you watch, play random replays of your friends or your own, and keep your colors, hit score configs and ReeSabers setup in your profile. The login opens in your browser.";

/// What the tab says and offers, by the login's state.
fn state_of(account: &AccountView) -> (String, Vec<(&'static str, AccountAction)>) {
    use AccountAction as A;
    match (account.phase, account.signed_in, &account.player) {
        (LoginPhase::Browser, ..) => (
            "Finish the login in your browser, then come back here.".into(),
            vec![("Cancel", A::Cancel)],
        ),
        (LoginPhase::Exchanging, ..) => ("Logging in…".into(), Vec::new()),
        (_, true, _) if account.needs_login => (
            "Your BeatLeader login is older than what the app now asks of it: log in again.".into(),
            vec![("Log in again", A::LogIn), ("Log out", A::LogOut)],
        ),
        (_, true, Some((name, id))) => (
            format!("Logged in as {name} (player {id})."),
            vec![("Switch account", A::SwitchAccount), ("Log out", A::LogOut)],
        ),
        (_, true, None) if account.unanswered => (
            "Logged in, but BeatLeader did not say who you are.".into(),
            vec![("Try again", A::Retry), ("Log out", A::LogOut)],
        ),
        (_, true, None) => ("Logged in.".into(), vec![("Log out", A::LogOut)]),
        (_, false, _) => (
            LOGGED_OUT.into(),
            vec![("Log in with BeatLeader", A::LogIn)],
        ),
    }
}

fn probe_name(action: AccountAction) -> &'static str {
    match action {
        AccountAction::LogIn => "login",
        AccountAction::SwitchAccount => "switch",
        AccountAction::Cancel => "cancel",
        AccountAction::LogOut => "logout",
        AccountAction::Retry => "retry",
    }
}

impl Ui {
    pub(super) fn account_tab(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let account = &cx.view.account;
        let (x, w) = (cx.left + 10.0, cx.width - 20.0);
        cx.heading(ui, y, "BeatLeader account");
        let (text, buttons) = state_of(account);
        let h = hint(ui, pos2(x, *y), w, &text, style::DIM);
        widgets::probe(
            ui,
            || "account:state".into(),
            Rect::from_min_size(pos2(x, *y), vec2(w, h)),
            Some(account.signed_in),
        );
        *y += h + 8.0;
        let f = font(13.0, Weight::Regular);
        let mut bx = x;
        for (label, action) in &buttons {
            let bw = text_width(ui, label, &f) + 28.0;
            let rect = Rect::from_min_size(pos2(bx, *y), vec2(bw, 30.0));
            let response = pill(
                ui,
                rect,
                Id::unique("account").with(*label),
                label,
                *action == AccountAction::LogIn,
                13.0,
            );
            widgets::probe(
                ui,
                || format!("account:{}", probe_name(*action)),
                rect,
                None,
            );
            if widgets::activated(&response) {
                actions.push(Action::Account(*action));
            }
            bx += bw + 8.0;
        }
        if !buttons.is_empty() {
            *y += 38.0;
        }
        if let Some(message) = &account.message {
            let h = hint(ui, pos2(x, *y), w, message, ERROR);
            widgets::probe(
                ui,
                || "account:message".into(),
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                None,
            );
            *y += h + 6.0;
        }
    }
}
