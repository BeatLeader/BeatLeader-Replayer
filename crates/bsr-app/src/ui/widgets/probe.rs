use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use egui::epaint::{ClippedShape, Shape, TextShape};
use egui::{Id, Rect, Ui};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe(pub Vec<ProbeEntry>);

pub type ProbeEntry = (String, [f32; 4], Option<bool>);

pub(in crate::ui) static PROBING: AtomicBool = AtomicBool::new(false);

const TEXT_CHARS_SHOWN: usize = 40;

pub(in crate::ui) fn probe_id() -> Id {
    Id::unique("bsr-ui-rects")
}

fn corners(r: Rect) -> [f32; 4] {
    [r.left(), r.top(), r.right(), r.bottom()]
}

pub(in crate::ui) fn probe(
    ui: &Ui,
    name: impl FnOnce() -> String,
    rect: Rect,
    state: Option<bool>,
) {
    if !PROBING.load(Relaxed) {
        return;
    }
    let entry = (name(), corners(rect), state);
    ui.ctx()
        .data_mut(|d| d.get_temp_mut_or_default::<Probe>(probe_id()).0.push(entry));
}

/// The frame's layout faults: a text its clip rect cuts at a side ("clipped:<n>:<text>"; top / bottom cuts are
/// scrolls) and a text a later opaque fill covers for a quarter of its visible area or more ("covered:<n>:<text>").
/// Texts scrolled out of their clip are not checked.
pub(in crate::ui) fn layout_faults(shapes: &[ClippedShape]) -> Vec<ProbeEntry> {
    fn flatten<'a>(s: &'a Shape, clip: Rect, out: &mut Vec<(Rect, &'a Shape)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| flatten(s, clip, out)),
            s => out.push((clip, s)),
        }
    }
    let mut flat = Vec::new();
    for c in shapes {
        flatten(&c.shape, c.clip_rect, &mut flat);
    }
    let name = |kind: &str, n: usize, t: &TextShape| {
        let text: String = t
            .galley
            .text()
            .chars()
            .filter(|c| !c.is_control())
            .take(TEXT_CHARS_SHOWN)
            .collect();
        format!("{kind}:{n}:{text}")
    };
    let mut out = Vec::new();
    let (mut clipped, mut covered) = (0, 0);
    for (i, (clip, s)) in flat.iter().enumerate() {
        let Shape::Text(t) = s else { continue };
        if t.galley.text().trim().is_empty() {
            continue;
        }
        let r = t.visual_bounding_rect();
        if !r.is_positive() || !r.intersects(*clip) {
            continue;
        }
        if r.right() > clip.right() + 1.0 || r.left() < clip.left() - 1.0 {
            out.push((name("clipped", clipped, t), corners(r), None));
            clipped += 1;
        }
        let area = r.intersect(*clip).area();
        let over = flat[i + 1..].iter().any(|(later_clip, later)| match later {
            Shape::Rect(f) if f.fill.a() == 255 => {
                let x = f.rect.intersect(r).intersect(*clip).intersect(*later_clip);
                x.is_positive() && x.area() >= 0.25 * area
            }
            _ => false,
        });
        if over {
            out.push((name("covered", covered, t), corners(r), None));
            covered += 1;
        }
    }
    out
}
