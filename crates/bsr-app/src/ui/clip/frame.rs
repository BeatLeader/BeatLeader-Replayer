//! The mask over the view, the rectangle and its handles, dragged; its GIF's size beside it.

use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind};

use super::{aspect, ClipEdit, FULL};
use crate::render::clip_size;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, text_width};

/// Of the view's width and height.
const MIN_SIDE: f32 = 0.04;
const HANDLE: f32 = 12.0;
const HANDLE_HIT: f32 = 18.0;
/// The handles' sides: -1 the left / top, 1 the right / bottom.
const HANDLES: [(i8, i8); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Grab {
    /// A new rectangle from the press.
    Draw,
    Move,
    Sides(i8, i8),
}

/// Both corners in the view, the sides MIN_SIDE at least.
fn limited(rect: Rect) -> Rect {
    let x0 = rect.min.x.min(rect.max.x).clamp(0.0, 1.0 - MIN_SIDE);
    let y0 = rect.min.y.min(rect.max.y).clamp(0.0, 1.0 - MIN_SIDE);
    Rect::from_min_max(
        pos2(x0, y0),
        pos2(
            rect.min.x.max(rect.max.x).clamp(x0 + MIN_SIDE, 1.0),
            rect.min.y.max(rect.max.y).clamp(y0 + MIN_SIDE, 1.0),
        ),
    )
}

fn dragged(grab: Grab, start: Rect, press: Pos2, at: Pos2) -> Rect {
    let d = at - press;
    match grab {
        Grab::Draw => limited(Rect::from_two_pos(press, at)),
        Grab::Move => start.translate(vec2(
            d.x.clamp(-start.min.x, 1.0 - start.max.x),
            d.y.clamp(-start.min.y, 1.0 - start.max.y),
        )),
        Grab::Sides(sx, sy) => {
            let mut r = start;
            match sx {
                -1 => r.min.x += d.x,
                1 => r.max.x += d.x,
                _ => {}
            }
            match sy {
                -1 => r.min.y += d.y,
                1 => r.max.y += d.y,
                _ => {}
            }
            limited(r)
        }
    }
}

fn cursor(grab: Grab) -> CursorIcon {
    match grab {
        Grab::Draw => CursorIcon::Crosshair,
        Grab::Move => CursorIcon::Move,
        Grab::Sides(0, _) => CursorIcon::ResizeVertical,
        Grab::Sides(_, 0) => CursorIcon::ResizeHorizontal,
        Grab::Sides(sx, sy) if sx == sy => CursorIcon::ResizeNwSe,
        Grab::Sides(..) => CursorIcon::ResizeNeSw,
    }
}

/// The handle on the sides `(sx, sy)` of the rectangle `shown`.
fn handle_center(shown: Rect, (sx, sy): (i8, i8)) -> Pos2 {
    pos2(
        shown.center().x + sx as f32 * shown.width() / 2.0,
        shown.center().y + sy as f32 * shown.height() / 2.0,
    )
}

/// The rectangle `rect` (fractions of the view) on the screen.
fn shown(screen: Rect, rect: Rect) -> Rect {
    let to_screen = |p: Pos2| screen.min + vec2(p.x * screen.width(), p.y * screen.height());
    Rect::from_min_max(to_screen(rect.min), to_screen(rect.max))
}

pub(super) fn clip_frame(
    ui: &egui::Ui,
    screen: Rect,
    edit: &mut ClipEdit,
    editable: bool,
    gif_size: u32,
) {
    if editable {
        drag(ui, screen, edit);
    } else {
        edit.drag = None;
    }
    let shown = shown(screen, edit.rect);
    paint(ui, screen, shown, editable);
    size_label(ui, screen, shown, edit, gif_size);
}

/// The press on what is under the pointer (a handle, the rectangle, the view), and the rectangle it moves.
fn drag(ui: &egui::Ui, screen: Rect, edit: &mut ClipEdit) {
    let to_fraction = |p: Pos2| {
        pos2(
            ((p.x - screen.left()) / screen.width()).clamp(0.0, 1.0),
            ((p.y - screen.top()) / screen.height()).clamp(0.0, 1.0),
        )
    };
    let layer = ui.interact(screen, Id::unique("clip-layer"), Sense::DRAG);
    let shown = shown(screen, edit.rect);
    let full = edit.rect == FULL;
    let body = ui.interact(shown, Id::unique("clip-rect"), Sense::DRAG);
    let mut under = None;
    for (k, sides) in HANDLES.iter().copied().enumerate() {
        let hit = Rect::from_center_size(handle_center(shown, sides), vec2(HANDLE_HIT, HANDLE_HIT));
        let handle = ui.interact(hit, Id::unique("clip-handle").with(k), Sense::DRAG);
        widgets::probe(ui, || format!("clip:handle{k}"), hit, None);
        if handle.hovered() && under.is_none() {
            under = Some(Grab::Sides(sides.0, sides.1));
        }
    }
    if under.is_none() && body.hovered() {
        under = Some(if full { Grab::Draw } else { Grab::Move });
    }
    if under.is_none() && layer.hovered() {
        under = Some(Grab::Draw);
    }
    // a press, its moves and its release can come in one frame: no drag_started then
    let (pressed, origin, down, at) = ui.input(|i| {
        let p = &i.pointer;
        (
            p.primary_pressed(),
            p.press_origin(),
            p.primary_down(),
            p.interact_pos(),
        )
    });
    if let (true, Some(grab), Some(origin)) = (pressed, under, origin) {
        edit.drag = Some((grab, edit.rect, to_fraction(origin)));
    }
    if let (Some((grab, start, press)), Some(at)) = (edit.drag, at) {
        edit.rect = dragged(grab, start, press, to_fraction(at));
    }
    match (edit.drag, under) {
        (Some((grab, ..)), _) | (None, Some(grab)) => ui.ctx().set_cursor_icon(cursor(grab)),
        _ => {}
    }
    if !down {
        edit.drag = None;
    }
    widgets::probe(ui, || "clip:layer".to_owned(), screen, None);
}

/// The mask around the rectangle, its outline and its handles.
fn paint(ui: &egui::Ui, screen: Rect, shown: Rect, editable: bool) {
    let painter = ui.painter();
    let shade = rgba(0, 0, 0, 0.5);
    for r in [
        Rect::from_min_max(screen.min, pos2(screen.right(), shown.top())),
        Rect::from_min_max(pos2(screen.left(), shown.bottom()), screen.max),
        Rect::from_min_max(
            pos2(screen.left(), shown.top()),
            pos2(shown.left(), shown.bottom()),
        ),
        Rect::from_min_max(
            pos2(shown.right(), shown.top()),
            pos2(screen.right(), shown.bottom()),
        ),
    ] {
        if r.is_positive() {
            painter.rect_filled(r, 0.0, shade);
        }
    }
    painter.rect_stroke(
        shown,
        0.0,
        Stroke::new(1.5, Color32::WHITE),
        StrokeKind::Inside,
    );
    widgets::probe(ui, || "clip:rect".to_owned(), shown, None);
    if editable {
        for sides in HANDLES {
            let r = Rect::from_center_size(handle_center(shown, sides), vec2(HANDLE, HANDLE));
            painter.rect_filled(r, 3.0, Color32::WHITE);
            painter.rect_stroke(r, 3.0, Stroke::new(2.0, style::ACCENT), StrokeKind::Inside);
        }
    }
}

/// The GIF's size in the rectangle's corner, above the bar when the rectangle reaches under it.
fn size_label(ui: &egui::Ui, screen: Rect, shown: Rect, edit: &ClipEdit, gif_size: u32) {
    let size = clip_size(edit.crop(), aspect(screen), gif_size);
    let dims = format!("{}×{}", size.0, size.1);
    let f = font(11.0, Weight::Regular);
    let w = text_width(ui, &dims, &f) + 12.0;
    let bottom = shown
        .bottom()
        .min(screen.bottom() - style::BAR_H)
        .max(shown.top() + 22.0);
    let label = Rect::from_min_size(
        pos2(shown.right() - 4.0 - w, bottom - 4.0 - 18.0),
        vec2(w, 18.0),
    );
    let painter = ui.painter();
    painter.rect_filled(label, 6.0, rgba(0, 0, 0, 0.6));
    painter.text(
        label.center(),
        Align2::CENTER_CENTER,
        dims,
        f,
        Color32::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_stay_in_the_view() {
        let r = limited(Rect::from_min_max(pos2(0.9, -0.2), pos2(1.3, 0.01)));
        assert_eq!(r.min, pos2(0.9, 0.0));
        assert_eq!(r.max, pos2(1.0, MIN_SIDE));
        let moved = dragged(
            Grab::Move,
            Rect::from_min_max(pos2(0.5, 0.5), pos2(0.9, 0.9)),
            pos2(0.6, 0.6),
            pos2(0.9, 0.2),
        );
        assert!((moved.max.x - 1.0).abs() < 1e-6 && (moved.min.y - 0.1).abs() < 1e-6);
        let sized = dragged(Grab::Sides(-1, 0), FULL, pos2(0.0, 0.5), pos2(0.25, 0.9));
        assert_eq!((sized.min.x, sized.min.y, sized.max.y), (0.25, 0.0, 1.0));
    }

    #[test]
    fn handles_sit_on_the_corners_and_sides() {
        let shown = Rect::from_min_max(pos2(10.0, 20.0), pos2(110.0, 70.0));
        assert_eq!(handle_center(shown, (-1, -1)), pos2(10.0, 20.0));
        assert_eq!(handle_center(shown, (0, 1)), pos2(60.0, 70.0));
        assert_eq!(handle_center(shown, (1, 0)), pos2(110.0, 45.0));
        assert_eq!(cursor(Grab::Sides(1, 1)), CursorIcon::ResizeNwSe);
        assert_eq!(cursor(Grab::Sides(-1, 1)), CursorIcon::ResizeNeSw);
        assert_eq!(cursor(Grab::Sides(0, -1)), CursorIcon::ResizeVertical);
    }
}
