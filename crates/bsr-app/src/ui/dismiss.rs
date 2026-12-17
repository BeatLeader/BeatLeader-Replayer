use std::sync::atomic::Ordering::Relaxed;

use egui::{Pos2, Rect};

use crate::ui::{widgets, Ui};

#[derive(Clone, Debug, Default)]
pub(super) struct Places {
    pub(super) select: Vec<Rect>,
    pub(super) panels: Vec<Rect>,
    pub(super) leaderboard: Vec<Rect>,
    pub(super) picker: Vec<Rect>,
    pub(super) context_menu: Vec<Rect>,
}

pub(super) fn inside(rects: &[Rect], p: Pos2) -> bool {
    rects.iter().any(|r| r.contains(p))
}

struct PointerInput {
    pressed: bool,
    press_origin: Option<Pos2>,
    primary_pressed: bool,
    primary_released: bool,
    at: Option<Pos2>,
    wheel: bool,
    window_blurred: bool,
    hover: Option<Pos2>,
}

impl PointerInput {
    fn read(ctx: &egui::Context) -> PointerInput {
        ctx.input(|i| PointerInput {
            pressed: i.pointer.any_pressed(),
            press_origin: i.pointer.press_origin(),
            primary_pressed: i.pointer.primary_pressed(),
            primary_released: i.pointer.primary_released(),
            at: i.pointer.interact_pos(),
            wheel: i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::MouseWheel { .. })),
            window_blurred: i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(false))),
            hover: i.pointer.hover_pos(),
        })
    }
}

impl Ui {
    pub(super) fn close_popups_pressed_outside(&mut self, ctx: &egui::Context) {
        self.previous_places = std::mem::take(&mut self.places);
        let dropdown_rects =
            widgets::OPEN_DROPDOWN_RECTS.with(|p| std::mem::take(&mut *p.borrow_mut()));
        self.previous_places
            .panels
            .extend(dropdown_rects.iter().copied());
        let p = &self.previous_places;
        let input = PointerInput::read(ctx);
        // egui's own popups (the colour pickers) close themselves on a press outside them: that press is theirs.
        let egui_popup = ctx.any_popup_open();
        let mut closed = Vec::new();
        if input.pressed && !egui_popup {
            if let Some(o) = input.press_origin {
                if self.select_open.is_some() && !inside(&p.select, o) {
                    self.select_open = None;
                    closed.push("select");
                }
                if self.hsv.open_select.is_some() && !inside(&dropdown_rects, o) {
                    self.hsv.open_select = None;
                    closed.push("hsvSelect");
                }
                if self.render_select_open.is_some() && !inside(&dropdown_rects, o) {
                    self.render_select_open = None;
                    closed.push("renderSelect");
                }
                if self.leaderboard_open && !inside(&p.leaderboard, o) {
                    self.leaderboard_open = false;
                    closed.push("leaderboard");
                }
                if self.picker_open && !inside(&p.picker, o) {
                    self.picker_open = false;
                    closed.push("picker");
                }
            }
        }
        if input.primary_pressed {
            self.press_at = input.press_origin;
        }
        let scrolled_away =
            |rects: &[Rect]| input.wheel && !input.hover.is_some_and(|h| inside(rects, h));
        if self.select_open.is_some() && (scrolled_away(&p.select) || input.window_blurred) {
            self.select_open = None;
            closed.push("select");
        }
        if self.hsv.open_select.is_some()
            && (scrolled_away(&dropdown_rects) || input.window_blurred)
        {
            self.hsv.open_select = None;
            closed.push("hsvSelect");
        }
        if self.render_select_open.is_some()
            && (scrolled_away(&dropdown_rects) || input.window_blurred)
        {
            self.render_select_open = None;
            closed.push("renderSelect");
        }
        if input.primary_released {
            let from = self.press_at.take();
            let click_out = |rects: &[Rect]| {
                from.is_some_and(|f| !inside(rects, f))
                    && input.at.is_some_and(|a| !inside(rects, a))
            };
            if !egui_popup
                && click_out(&p.panels)
                && (self.settings_open || self.popover.is_some() || self.card_pinned.is_some())
            {
                self.settings_open = false;
                self.popover = None;
                self.card_pinned = None;
                closed.push("panels");
            }
            if self.context_menu.is_some() && click_out(&p.context_menu) {
                self.context_menu = None;
                closed.push("contextMenu");
            }
        }
        if !closed.is_empty() && widgets::PROBING.load(Relaxed) {
            println!(
                "{}",
                serde_json::json!({"event": "outsideClosed", "closed": closed, "at": input.press_origin.or(input.at).map(|q| [q.x, q.y])})
            );
        }
    }
}
