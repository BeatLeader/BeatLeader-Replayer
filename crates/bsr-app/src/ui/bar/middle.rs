use bsr_shell_core::settings::Settings;
use bsr_shell_play::mapview::{center_layout, BarWidths, BAR_GAP};
use egui::pos2;

use super::time::{self, TimeText};
use super::{BarRow, PLAYER_CHIP_NARROW};
use crate::ui::mapview::LB_BUTTON;
use crate::ui::{Action, Ui, View};

const ITEM_GAP: f32 = 4.0;
const CHIP_GAP: f32 = 6.0;
const MID_GAP: f32 = 6.0;
const CHIP_LEAST: f32 = 48.0;
const CHIPS_MIN_ROOM_FOR_BACK: f32 = 200.0;

/// The row's edges: its left, the time's left (after the play buttons), `rx` as the right buttons left it, its right.
pub(super) struct RowEdges {
    pub(super) left: f32,
    pub(super) time: f32,
    pub(super) rx: f32,
    pub(super) right: f32,
}

impl Ui {
    /// The time (and the map view's seek steps) after the play buttons, or in the row's centre (barCenterTime) while
    /// both sides fit beside it; then the chips.
    pub(super) fn middle_and_chips(
        &mut self,
        ui: &mut egui::Ui,
        row: &BarRow,
        edges: RowEdges,
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let time = TimeText::new(ui, row, view, s, self.beat_edit.as_deref());
        let precision = view
            .map_view
            .as_ref()
            .map(|mv| (mv, self.precision_width(ui)));
        let live = view.live.as_ref();
        let live_menu = live.is_some_and(|l| l.menu);
        let time_w = if live_menu {
            0.0
        } else {
            time::MARGIN_LEFT + time.width() + time::MARGIN_RIGHT
        };
        let pill_w = live.map_or(0.0, |l| {
            self.live_pill_width(ui, l, row.narrow640) + ITEM_GAP
        });
        let mid = time_w + pill_w + precision.map_or(0.0, |(_, w)| MID_GAP + w);
        let chips_at = edges.time - time::MARGIN_LEFT;
        let widths = BarWidths {
            row: f64::from(edges.right - edges.left),
            mid: f64::from(mid),
            right: f64::from((edges.right - edges.rx - ITEM_GAP).max(0.0)),
            left: f64::from(chips_at - edges.left + chips_least_width(row, view)),
            gap: BAR_GAP,
        };
        let centered = center_layout(s.truthy("barCenterTime"), widths);
        let mid_left = edges.left + (edges.right - edges.left - mid) / 2.0;
        let time_at = if centered {
            mid_left + time::MARGIN_LEFT
        } else {
            edges.time
        };
        let mut end = if live_menu {
            time_at - time::MARGIN_LEFT
        } else {
            time.paint(ui, time_at, row.cy, &mut self.beat_edit, actions) + time::MARGIN_RIGHT
        };
        if let Some(l) = live {
            let at = if live_menu { end } else { end + ITEM_GAP };
            end = self.live_pill(ui, pos2(at, row.cy), row.button, row.narrow640, l, actions);
        }
        if centered {
            if let Some((mv, _)) = precision {
                self.precision_group(ui, end + MID_GAP, row.cy, mv, actions);
            }
            if !live_menu {
                self.chips_and_tools(ui, row, chips_at, mid_left, view, actions);
            }
        } else {
            let mut x = end + ITEM_GAP;
            if let Some((mv, w)) = precision {
                if end + MID_GAP + w <= edges.rx - 8.0 + 1.0 {
                    x = self.precision_group(ui, end + MID_GAP, row.cy, mv, actions) + ITEM_GAP;
                }
            }
            if !live_menu {
                self.chips_and_tools(ui, row, x, edges.rx, view, actions);
            }
        }
    }

    fn chips_and_tools(
        &mut self,
        ui: &mut egui::Ui,
        row: &BarRow,
        mut x: f32,
        rx: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let cy = row.cy;
        let leaderboard = view.map_view.as_ref().map_or(0.0, |_| LB_BUTTON + CHIP_GAP);
        if view.map_view.as_ref().is_some_and(|m| m.replay)
            && rx - 8.0 - x - leaderboard > CHIPS_MIN_ROOM_FOR_BACK
        {
            x = self.back_chip(ui, x, cy, actions);
        }
        let room = rx - 8.0 - x - leaderboard;
        let end = self.chips(ui, pos2(x, cy), room, view);
        if let Some(map_view) = &view.map_view {
            if end + LB_BUTTON <= rx - 8.0 + 1.0 {
                self.leaderboard_button(ui, end, cy, map_view);
            }
        }
    }
}

/// The chips' least width: one that shrinks counts at most CHIP_LEAST, the leaderboard button whole.
fn chips_least_width(row: &BarRow, view: &View) -> f32 {
    let map_view = view.map_view.as_ref();
    let mut chips = Vec::new();
    if map_view.is_some_and(|m| m.replay) {
        chips.push(CHIP_LEAST);
    }
    if let Some(song) = &view.song {
        chips.push(CHIP_LEAST);
        if view.preview {
            chips.push(CHIP_LEAST);
        } else if song.player.is_some() {
            chips.push(if row.narrow520 {
                PLAYER_CHIP_NARROW
            } else {
                CHIP_LEAST
            });
        }
    }
    if map_view.is_some_and(|m| m.leaderboard_button) {
        chips.push(LB_BUTTON);
    }
    chips.iter().map(|w| w + CHIP_GAP).sum()
}
