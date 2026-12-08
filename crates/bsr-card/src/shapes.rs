use tiny_skia::{Path, PathBuilder, Rect};

/// Cubic Bezier handle length of a quarter circle, per unit radius.
const KAPPA: f32 = 0.552_284_8;

#[derive(Clone, Copy)]
pub struct Corners {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl Corners {
    pub fn all(radius: f32) -> Corners {
        Corners {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }
}

pub fn push_rounded_rect(path: &mut PathBuilder, rect: Rect, corners: Corners) {
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let Corners {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    } = corners;
    path.move_to(left + top_left, top);
    path.line_to(right - top_right, top);
    quarter(
        path,
        (right - top_right, top),
        (right, top + top_right),
        Turn::RightDown,
    );
    path.line_to(right, bottom - bottom_right);
    quarter(
        path,
        (right, bottom - bottom_right),
        (right - bottom_right, bottom),
        Turn::DownLeft,
    );
    path.line_to(left + bottom_left, bottom);
    quarter(
        path,
        (left + bottom_left, bottom),
        (left, bottom - bottom_left),
        Turn::LeftUp,
    );
    path.line_to(left, top + top_left);
    quarter(
        path,
        (left, top + top_left),
        (left + top_left, top),
        Turn::UpRight,
    );
    path.close();
}

pub fn rounded_rect(rect: Rect, corners: Corners) -> Option<Path> {
    let mut path = PathBuilder::new();
    push_rounded_rect(&mut path, rect, corners);
    path.finish()
}

/// The direction a quarter circle starts in, then the one it ends in (y down).
#[derive(Clone, Copy)]
enum Turn {
    RightDown,
    DownLeft,
    LeftUp,
    UpRight,
    DownRight,
}

fn quarter(path: &mut PathBuilder, from: (f32, f32), to: (f32, f32), turn: Turn) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let (first, second) = match turn {
        Turn::RightDown | Turn::LeftUp => {
            ((from.0 + dx * KAPPA, from.1), (to.0, to.1 - dy * KAPPA))
        }
        Turn::DownLeft | Turn::UpRight | Turn::DownRight => {
            ((from.0, from.1 + dy * KAPPA), (to.0 - dx * KAPPA, to.1))
        }
    };
    path.cubic_to(first.0, first.1, second.0, second.1, to.0, to.1);
}

/// The inner panel: a rounded rectangle inside the frame with the top right corner taken by the difficulty tab.
pub struct Panel {
    pub rect: Rect,
    pub radius: f32,
    pub tab_left: f32,
    pub tab_bottom: f32,
    pub tab_corner: f32,
    pub fillet: f32,
}

impl Panel {
    pub fn push(&self, path: &mut PathBuilder) {
        let (left, top, right, bottom) = (
            self.rect.left(),
            self.rect.top(),
            self.rect.right(),
            self.rect.bottom(),
        );
        let (radius, fillet, corner) = (self.radius, self.fillet, self.tab_corner);
        let (tab_left, tab_bottom) = (self.tab_left, self.tab_bottom);
        path.move_to(left + radius, top);
        path.line_to(tab_left - fillet, top);
        quarter(
            path,
            (tab_left - fillet, top),
            (tab_left, top + fillet),
            Turn::RightDown,
        );
        path.line_to(tab_left, tab_bottom - corner);
        quarter(
            path,
            (tab_left, tab_bottom - corner),
            (tab_left + corner, tab_bottom),
            Turn::DownRight,
        );
        path.line_to(right - fillet, tab_bottom);
        quarter(
            path,
            (right - fillet, tab_bottom),
            (right, tab_bottom + fillet),
            Turn::RightDown,
        );
        path.line_to(right, bottom - radius);
        quarter(
            path,
            (right, bottom - radius),
            (right - radius, bottom),
            Turn::DownLeft,
        );
        path.line_to(left + radius, bottom);
        quarter(
            path,
            (left + radius, bottom),
            (left, bottom - radius),
            Turn::LeftUp,
        );
        path.line_to(left, top + radius);
        quarter(
            path,
            (left, top + radius),
            (left + radius, top),
            Turn::UpRight,
        );
        path.close();
    }

    /// Signed distance to the outline, negative inside.
    pub fn distance(&self, x: f32, y: f32) -> f32 {
        let panel = rounded_rect_distance(self.rect, self.radius, x, y);
        let tab_rect = Rect::from_ltrb(
            self.tab_left,
            self.rect.top() - self.tab_bottom,
            self.rect.right() + self.tab_bottom,
            self.tab_bottom,
        );
        let tab = tab_rect.map_or(f32::MAX, |rect| {
            rounded_rect_distance(rect, self.tab_corner, x, y)
        });
        panel.max(-tab)
    }
}

pub fn rounded_rect_distance(rect: Rect, radius: f32, x: f32, y: f32) -> f32 {
    let (half_width, half_height) = (rect.width() / 2.0, rect.height() / 2.0);
    let qx = (x - rect.left() - half_width).abs() - half_width + radius;
    let qy = (y - rect.top() - half_height).abs() - half_height + radius;
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius
}

/// The page's star icon (shared/icons.json "star") in a `size` square at (x, y).
pub fn star(x: f32, y: f32, size: f32) -> Option<Path> {
    const POINTS: [(f32, f32); 10] = [
        (12.0, 2.0),
        (15.0, 8.5),
        (22.0, 9.4),
        (16.8, 14.2),
        (18.2, 21.2),
        (12.0, 17.8),
        (5.8, 21.2),
        (7.2, 14.2),
        (2.0, 9.4),
        (9.0, 8.5),
    ];
    let scale = size / 24.0;
    let mut path = PathBuilder::new();
    for (i, (px, py)) in POINTS.iter().enumerate() {
        let (px, py) = (x + px * scale, y + py * scale);
        if i == 0 {
            path.move_to(px, py);
        } else {
            path.line_to(px, py);
        }
    }
    path.close();
    path.finish()
}

/// Three bars, as the context icon: `height` tall with the bottoms at `bottom`.
pub fn bars(left: f32, bottom: f32, width: f32, height: f32) -> Option<Path> {
    const BARS: [(f32, f32); 3] = [(0.0, 0.55), (0.37, 1.0), (0.74, 0.72)];
    let bar_width = width * 0.26;
    let mut path = PathBuilder::new();
    for (offset, fraction) in BARS {
        let rect = Rect::from_xywh(
            left + offset * width,
            bottom - height * fraction,
            bar_width,
            height * fraction,
        )?;
        path.push_rect(rect);
    }
    path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rect_distance_signs() {
        let rect = Rect::from_ltrb(0.0, 0.0, 10.0, 10.0).unwrap();
        assert!(rounded_rect_distance(rect, 2.0, 5.0, 5.0) < 0.0);
        assert!((rounded_rect_distance(rect, 2.0, 5.0, 12.0) - 2.0).abs() < 1e-4);
        assert!(rounded_rect_distance(rect, 2.0, 0.2, 0.2) > 0.0);
    }

    #[test]
    fn tab_cuts_the_panel() {
        let panel = Panel {
            rect: Rect::from_ltrb(10.0, 10.0, 200.0, 100.0).unwrap(),
            radius: 5.0,
            tab_left: 150.0,
            tab_bottom: 30.0,
            tab_corner: 6.0,
            fillet: 3.0,
        };
        assert!(panel.distance(170.0, 20.0) > 0.0);
        assert!(panel.distance(170.0, 40.0) < 0.0);
        assert!(panel.distance(100.0, 20.0) < 0.0);
    }
}
