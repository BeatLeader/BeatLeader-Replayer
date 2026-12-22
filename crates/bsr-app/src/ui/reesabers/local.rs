use bsr_shell_reesabers as rs;
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::controls::button;
use super::{ReeUi, ERROR};
use crate::app::reesabers::{ReeAction, ReeView};
use crate::platform::FileDialog;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, text_width};
use crate::ui::Action;

impl ReeUi {
    /// The local presets' controls: a file, a URL, what the last load said.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn local(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        actions: &mut Vec<Action>,
    ) {
        *y += 6.0;
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            "Local presets",
            font(13.0, Weight::Semibold),
            style::TEXT,
        );
        *y += 24.0;
        *y += hint(ui, pos2(x, *y), w, rs::LOCAL_HINT, style::FAINT) + 6.0;
        let refusal = v.profile.user.pick_refusal();
        if let Some(refusal) = refusal {
            *y += hint(ui, pos2(x, *y), w, refusal, style::FAINT) + 6.0;
        }
        let (r, pick) = button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::FolderOpen),
            "Load from a file",
            "localFile",
            !v.local_loading && refusal.is_none(),
        );
        let _ = ui
            .interact(r, Id::unique("ree-local-file-tip"), Sense::hover())
            .on_hover_text(refusal.unwrap_or("Load a .reesaber or .json preset from this device."));
        if pick {
            actions.push(Action::FileDialog(FileDialog::ReesaberPreset));
        }
        *y += 38.0;
        if v.local_added != self.local_added_seen {
            self.local_added_seen = v.local_added;
            self.local_url.clear();
        }
        let label = "Load from a URL";
        let button_width = 28.0 + text_width(ui, label, &font(13.0, Weight::Regular)) + 21.0;
        let field = Rect::from_min_size(
            pos2(x, *y + 1.0),
            vec2((w - button_width - 8.0).max(80.0), 28.0),
        );
        let edit = egui::TextEdit::singleline(&mut self.local_url)
            .id(Id::unique("ree-local-url"))
            .font(font(13.0, Weight::Regular))
            .hint_text("https://.../preset.reesaber")
            .margin(vec2(6.0, 4.0))
            .interactive(refusal.is_none());
        let resp = ui.put(field, edit);
        widgets::probe(ui, || "ree:localUrlText".into(), field, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !v.local_loading && refusal.is_none() && !self.local_url.trim().is_empty();
        let (load_rect, load) = button(
            ui,
            icons,
            field.right() + 8.0,
            *y,
            Some(Icon::Globe),
            label,
            "localUrl",
            ready,
        );
        let _ = ui
            .interact(load_rect, Id::unique("ree-local-url-tip"), Sense::hover())
            .on_hover_text(refusal.unwrap_or("Load a .reesaber or .json preset from a link."));
        if ready && (load || enter) {
            actions.push(Action::Ree(ReeAction::LoadLocalUrl(self.local_url.clone())));
        }
        *y += 38.0;
        let said = if v.local_loading {
            Some(("Loading...", style::DIM))
        } else {
            v.local_message
                .as_ref()
                .map(|(text, error)| (text.as_str(), if *error { ERROR } else { style::DIM }))
        };
        if let Some((text, color)) = said {
            let h = hint(ui, pos2(x, *y), w, text, color);
            widgets::probe(
                ui,
                || {
                    format!(
                        "ree:localMessage:{}",
                        text.chars().take(80).collect::<String>()
                    )
                },
                Rect::from_min_size(pos2(x, *y), vec2(w, h)),
                Some(color == ERROR),
            );
            *y += h + 6.0;
        }
    }
}
