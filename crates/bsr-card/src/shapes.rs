use tiny_skia::{Path, PathBuilder, Rect, Transform};

use crate::layout as l;

/// A path command, in the coordinates of the SVG it came from.
enum Segment {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

// The BeatLeader Replays logo (beatleader-website public/assets/replays.svg): its ring and two rewind chevrons; the
// cards' icons and BLReplay.svg's arrows, the arcs as curves (build.rs).
include!(concat!(env!("OUT_DIR"), "/logo.rs"));

/// The cards' icons (the page's icon()), in their view boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    List,
    Eye,
    Dot,
    Map,
}

impl Icon {
    fn shape(self) -> (&'static [Segment], [f32; 4]) {
        match self {
            Icon::Play => (PLAY, PLAY_VIEW_BOX),
            Icon::List => (LIST, LIST_VIEW_BOX),
            Icon::Eye => (EYE, EYE_VIEW_BOX),
            Icon::Dot => (DOT, DOT_VIEW_BOX),
            Icon::Map => (MAP, MAP_VIEW_BOX),
        }
    }
}

fn append(path: &mut PathBuilder, segments: &[Segment]) {
    for segment in segments {
        match *segment {
            Segment::Move(x, y) => path.move_to(x, y),
            Segment::Line(x, y) => path.line_to(x, y),
            Segment::Cubic(x1, y1, x2, y2, x, y) => path.cubic_to(x1, y1, x2, y2, x, y),
            Segment::Close => path.close(),
        }
    }
}

fn build(parts: &[&[Segment]], transform: Transform) -> Option<Path> {
    let mut path = PathBuilder::new();
    for segments in parts {
        append(&mut path, segments);
    }
    path.finish()?.transform(transform)
}

/// The icon in a `size` square at (x, y), as an SVG with its view box draws it (`xMidYMid meet`).
pub fn icon(icon: Icon, x: f32, y: f32, size: f32) -> Option<Path> {
    let (segments, [_, _, width, height]) = icon.shape();
    let scale = (size / width).min(size / height);
    let transform = Transform::from_translate(
        x + (size - width * scale) / 2.0,
        y + (size - height * scale) / 2.0,
    )
    .pre_scale(scale, scale);
    build(&[segments], transform)
}

/// The logo's two chevrons, in the logo's units moved by `transform`.
pub fn chevrons(transform: Transform) -> Option<Path> {
    build(&[LOGO_CHEVRONS], transform)
}

/// The whole logo (ring and chevrons), in the logo's units moved by `transform`.
pub fn logo_shapes(transform: Transform) -> Option<Path> {
    build(&[LOGO_RING, LOGO_CHEVRONS], transform)
}

/// BLReplay.svg's ring (its 1080 units moved by `transform`): the rounded square 105..975 (radius 87) stroked 83.35
/// wide with round joins, i.e. the band between the square grown and shrunk by half the stroke.
pub fn blreplay_ring(transform: Transform) -> Option<Path> {
    const HALF: f32 = 83.35 / 2.0;
    let outer = Rect::from_ltrb(105.0 - HALF, 105.0 - HALF, 975.0 + HALF, 975.0 + HALF)?;
    let inner = Rect::from_ltrb(105.0 + HALF, 105.0 + HALF, 975.0 - HALF, 975.0 - HALF)?;
    let mut path = PathBuilder::new();
    append_rounded_rect(&mut path, outer, 87.0 + HALF);
    // the hole wound the other way, so that the band fills by the non-zero rule
    let hole = rounded_rect(inner, 87.0 - HALF)?
        .transform(Transform::from_row(-1.0, 0.0, 0.0, 1.0, 1080.0, 0.0))?;
    path.push_path(&hole);
    path.finish()?.transform(transform)
}

/// BLReplay.svg's two arrows, its 1080 units moved by `transform`.
pub fn blreplay_arrows(transform: Transform) -> Option<Path> {
    build(&[BLREPLAY_ARROWS], transform)
}

/// Cubic Bezier handle length of a quarter circle, per unit radius.
const KAPPA: f32 = 0.552_284_8;

pub fn rounded_rect(rect: Rect, radius: f32) -> Option<Path> {
    let mut path = PathBuilder::new();
    append_rounded_rect(&mut path, rect, radius);
    path.finish()
}

fn append_rounded_rect(path: &mut PathBuilder, rect: Rect, radius: f32) {
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    path.move_to(left + radius, top);
    path.line_to(right - radius, top);
    quarter(
        path,
        (right - radius, top),
        (right, top + radius),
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

/// The panel (the page's panelPath()) in CSS px: a rounded rectangle inside the frame with the difficulty tab,
/// `tab_width` x `tab_height`, notched out of its top right corner.
pub fn panel(height: f32, tab_width: f32, tab_height: f32) -> Option<Path> {
    let (frame, radius, corner, fillet) =
        (l::FRAME, l::PANEL_RADIUS, l::NOTCH_RADIUS, l::NOTCH_FILLET);
    let (left, top, right, bottom) = (frame, frame, l::WIDTH - frame, height - frame);
    let (tab_left, tab_bottom) = (l::WIDTH - tab_width, tab_height);
    let mut path = PathBuilder::new();
    path.move_to(left, top + radius);
    quarter(
        &mut path,
        (left, top + radius),
        (left + radius, top),
        Turn::UpRight,
    );
    path.line_to(tab_left - corner, top);
    quarter(
        &mut path,
        (tab_left - corner, top),
        (tab_left, top + corner),
        Turn::RightDown,
    );
    path.line_to(tab_left, tab_bottom - fillet);
    quarter(
        &mut path,
        (tab_left, tab_bottom - fillet),
        (tab_left + fillet, tab_bottom),
        Turn::DownRight,
    );
    path.line_to(right - corner, tab_bottom);
    quarter(
        &mut path,
        (right - corner, tab_bottom),
        (right, tab_bottom + corner),
        Turn::RightDown,
    );
    path.line_to(right, bottom - radius);
    quarter(
        &mut path,
        (right, bottom - radius),
        (right - radius, bottom),
        Turn::DownLeft,
    );
    path.line_to(left + radius, bottom);
    quarter(
        &mut path,
        (left + radius, bottom),
        (left, bottom - radius),
        Turn::LeftUp,
    );
    path.close();
    path.finish()
}

/// The logo in CSS px, posed on the card.
pub fn logo() -> Option<Path> {
    let pose = Transform::from_translate(l::LOGO_POSITION.0, l::LOGO_POSITION.1)
        .pre_rotate(l::LOGO_ANGLE_DEG)
        .pre_scale(l::LOGO_SCALE, l::LOGO_SCALE)
        .pre_translate(-l::LOGO_CENTER.0, -l::LOGO_CENTER.1);
    logo_shapes(pose)
}

/// The page's star icon (viewBox 24) in a `size` square at (x, y).
pub fn star(x: f32, y: f32, size: f32) -> Option<Path> {
    const POINTS: [(f32, f32); 10] = [
        (12.0, 1.6),
        (15.1, 8.2),
        (22.3, 9.06),
        (17.0, 14.02),
        (18.4, 21.16),
        (12.0, 17.62),
        (5.6, 21.16),
        (7.0, 14.02),
        (1.7, 9.06),
        (8.9, 8.2),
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

/// The page's podium icon (viewBox 16), the context chip's, in a `size` square at (x, y).
pub fn podium(x: f32, y: f32, size: f32) -> Option<Path> {
    const BARS: [(f32, f32, f32, f32); 3] = [
        (6.0, 2.0, 4.0, 12.0),
        (1.0, 7.0, 4.0, 7.0),
        (11.0, 5.0, 4.0, 9.0),
    ];
    let scale = size / 16.0;
    let mut path = PathBuilder::new();
    for (left, top, width, height) in BARS {
        path.push_rect(Rect::from_xywh(
            x + left * scale,
            y + top * scale,
            width * scale,
            height * scale,
        )?);
    }
    path.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_crosses_the_card() {
        let bounds = logo().unwrap().bounds();
        assert!(bounds.left() < 0.0 && bounds.right() > l::WIDTH);
    }

    #[test]
    fn panel_leaves_the_frame_and_the_notch() {
        let bounds = panel(l::HEIGHT, 120.0, 27.0).unwrap().bounds();
        assert_eq!(
            (bounds.left(), bounds.top(), bounds.right(), bounds.bottom()),
            (6.0, 6.0, 506.0, 262.0)
        );
    }
}
