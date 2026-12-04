use egui::{pos2, vec2, Align2, Id, Rect};

use super::rows::PaneCtx;
use crate::app::my_maps::FolderOrigin;
use crate::platform::FileDialog;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, pill, row, segmented, text_width};
use crate::ui::{Action, Ui};

const CACHE_CAPS_MB: [(u64, &str); 5] = [
    (512, "512 MB"),
    (1024, "1 GB"),
    (2048, "2 GB"),
    (4096, "4 GB"),
    (8192, "8 GB"),
];
const DEFAULT_CACHE_CAP: usize = 2;

#[allow(clippy::too_many_arguments)]
fn file_button(
    ui: &egui::Ui,
    icons: &mut Icons,
    x: f32,
    y: f32,
    icon: Icon,
    label: &str,
    id: &str,
    tip: &str,
) -> (f32, bool) {
    let f = font(13.0, Weight::Regular);
    let bw = 12.0 + 14.0 + 7.0 + text_width(ui, label, &f) + 14.0;
    let br = Rect::from_min_size(pos2(x, y), vec2(bw, 30.0));
    let response = pill(ui, br, Id::unique("files").with(id), "", false, 13.0).on_hover_text(tip);
    icons.paint(
        ui,
        icon,
        Rect::from_min_size(
            pos2(br.left() + 12.0, br.center().y - 7.0),
            vec2(14.0, 14.0),
        ),
        style::TEXT,
    );
    ui.painter().text(
        pos2(br.left() + 12.0 + 14.0 + 7.0, br.center().y),
        Align2::LEFT_CENTER,
        label,
        f,
        style::TEXT,
    );
    widgets::probe(ui, || format!("files:{id}"), br, None);
    (bw, widgets::activated(&response))
}

impl Ui {
    pub(super) fn files_tab(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let (left, width, view) = (cx.left, cx.width, cx.view);
        let x = left + 10.0;
        cx.heading(ui, y, "Replays");
        if file_button(
            ui,
            &mut self.icons,
            x,
            *y,
            Icon::FolderOpen,
            "Open replay files",
            "open",
            "Open a .bsor replay and its map .zip, or drop them here.",
        )
        .1
        {
            actions.push(Action::FileDialog(FileDialog::OpenReplays));
        }
        *y += 38.0;
        self.files_links(ui, y, left, width, view, actions);
        cx.heading(ui, y, "Local maps");
        let (bw, pick) = file_button(
            ui,
            &mut self.icons,
            x,
            *y,
            Icon::FolderOpen,
            "Select CustomLevels folder",
            "pick",
            "Choose your Beat Saber or maps folder; My maps lists it.",
        );
        if pick {
            actions.push(Action::PickMapsFolder);
        }
        if file_button(
            ui,
            &mut self.icons,
            x + bw + 6.0,
            *y,
            Icon::Xmark,
            "Clear selection",
            "clear",
            "Forget the chosen folder; the game's own is used again.",
        )
        .1
        {
            actions.push(Action::ClearMapsFolder);
        }
        *y += 36.0;
        let status = match (&view.my_maps.folder, view.my_maps.from) {
            (Some(f), FolderOrigin::Game) => format!("The game's maps: {f}"),
            (Some(f), _) => format!("Selected: {f}"),
            (None, _) => "No CustomLevels folder selected.".to_owned(),
        };
        *y += hint(ui, pos2(x, *y), width - 20.0, &status, style::FAINT) + 6.0;
        cx.heading(ui, y, "Playlists");
        self.files_playlists(ui, y, left, width, view, actions);
        cx.heading(ui, y, "Disk cache");
        cache_cap_row(ui, y, cx, actions);
        cx.heading(ui, y, "Settings");
        let (bw, export) = file_button(
            ui,
            &mut self.icons,
            x,
            *y,
            Icon::FileExport,
            "Export",
            "export",
            "Export settings to a file.",
        );
        if export {
            actions.push(Action::FileDialog(FileDialog::ExportSettings));
        }
        if file_button(
            ui,
            &mut self.icons,
            x + bw + 6.0,
            *y,
            Icon::FileImport,
            "Import",
            "import",
            "Import settings from a file.",
        )
        .1
        {
            actions.push(Action::FileDialog(FileDialog::ImportSettings));
        }
        *y += 38.0;
    }
}

fn cache_cap_row(ui: &egui::Ui, y: &mut f32, cx: PaneCtx, actions: &mut Vec<Action>) {
    let r = Rect::from_min_size(pos2(cx.left, *y), vec2(cx.width, 36.0));
    row(ui, r, "Keep at most");
    let labels: Vec<&str> = CACHE_CAPS_MB.iter().map(|c| c.1).collect();
    let chosen = CACHE_CAPS_MB
        .iter()
        .position(|c| c.0 == cx.view.cache_cap_mb)
        .unwrap_or(DEFAULT_CACHE_CAP);
    let seg_w = labels
        .iter()
        .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
        .sum::<f32>()
        + 6.0;
    let (_, clicked) = segmented(
        ui,
        pos2(r.right() - 10.0 - seg_w, r.center().y - 14.0),
        Id::unique("cache-cap"),
        &labels,
        chosen,
        false,
        12.0,
    );
    if let Some(i) = clicked {
        actions.push(Action::CacheCap(CACHE_CAPS_MB[i].0));
    }
    *y += 38.0;
    *y += hint(
        ui,
        pos2(cx.left + 10.0, *y),
        cx.width - 20.0,
        "Downloads stay on disk to load faster; past this size the longest unused go first.",
        style::FAINT,
    ) + 6.0;
}
