//! The environment pictures (web/env-shots.js): the start page's behind the open box, the loading screen's over the
//! scene and under the rest of the UI, with the page's CSS fades.

use egui::{pos2, vec2, Color32, Id, Rect};

use super::{glass, widgets, Ui};
use crate::app::envshots::{card_base, EnvBgView, Picture, START_BACK, START_OVERLAY};

/// ui.css .startBg img: 24 px past each edge of the window.
const START_INSET: f32 = 24.0;

/// A CSS opacity transition's value: `on` the target, `secs` its duration, the --ease curve from where it stands.
fn fade(ctx: &egui::Context, id: Id, on: bool, secs: f32) -> f32 {
    let a = widgets::anim(ctx, id, on, secs);
    if on {
        widgets::ease(a)
    } else {
        1.0 - widgets::ease(1.0 - a)
    }
}

/// The picture's place covering `rect` (object-fit: cover, centred).
fn cover(rect: Rect, size: [usize; 2]) -> Rect {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let s = (rect.width() / w).max(rect.height() / h);
    Rect::from_center_size(rect.center(), vec2(w * s, h * s))
}

/// The part of the picture placed at `place` that `rect` shows (its UV rect).
fn uv_of(rect: Rect, place: Rect) -> Rect {
    let f = |p: egui::Pos2| {
        pos2(
            (p.x - place.left()) / place.width(),
            (p.y - place.top()) / place.height(),
        )
    };
    Rect::from_min_max(f(rect.min), f(rect.max))
}

/// A named rect for --ui-rects (widgets::probe without a Ui).
pub(super) fn probe_at(ctx: &egui::Context, name: &str, rect: Rect, state: Option<bool>) {
    if !widgets::PROBING.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let entry = (
        name.to_owned(),
        [rect.left(), rect.top(), rect.right(), rect.bottom()],
        state,
    );
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<widgets::Probe>(widgets::probe_id())
            .0
            .push(entry)
    });
}

impl Ui {
    /// A picture's textures, its card backdrop's too (made once per picture).
    fn env_texture(&mut self, p: &Picture) -> (egui::TextureId, Option<egui::TextureId>) {
        if let Some(t) = self.env_tex.iter().find(|t| t.0 == p.key) {
            return (t.1.id(), t.2.as_ref().map(|c| c.id()));
        }
        let tex = self.ctx.load_texture(
            format!("env-{}", p.key),
            (*p.image).clone(),
            egui::TextureOptions::LINEAR,
        );
        let card = p.card.as_ref().map(|c| {
            self.ctx.load_texture(
                format!("env-card-{}", p.key),
                (**c).clone(),
                egui::TextureOptions::LINEAR,
            )
        });
        let ids = (tex.id(), card.as_ref().map(|c| c.id()));
        self.env_tex.push((p.key, tex, card));
        ids
    }

    /// Lets go of the textures of pictures no longer shown.
    pub(super) fn env_prune(&mut self, v: &EnvBgView) {
        let keys: Vec<u64> = v
            .start
            .iter()
            .map(|p| p.key)
            .chain(v.layers.iter().flatten().map(|l| l.0.key))
            .collect();
        self.env_tex.retain(|t| keys.contains(&t.0));
    }

    /// #loadBg over the scene, under every panel: black at the element's opacity, then the two layers added at their
    /// opacity times the element's, which is the page's group opacity exactly (black adds nothing).
    pub(super) fn load_bg(&mut self, painter: &egui::Painter, screen: Rect, v: &EnvBgView) {
        let ctx = &painter.ctx().clone();
        let el = fade(
            ctx,
            Id::unique("loadBg"),
            v.load_on,
            if v.load_on { 0.25 } else { 0.6 },
        );
        let a: Vec<f32> = (0..2)
            .map(|k| {
                fade(
                    ctx,
                    Id::unique("loadBg layer").with(k),
                    v.layers[k].as_ref().is_some_and(|l| l.1),
                    0.9,
                )
            })
            .collect();
        if el <= 0.0 {
            return;
        }
        painter.rect_filled(
            screen,
            0.0,
            Color32::from_black_alpha((el * 255.0).round() as u8),
        );
        // The layers' weights: the upper one's opacity, the lower one's under what the upper lets through.
        let w = [a[0] * (1.0 - a[1]), a[1]];
        for (k, wk) in w.into_iter().enumerate() {
            let Some((p, _)) = v.layers[k].as_ref() else {
                continue;
            };
            let g = (el * wk * 255.0).round() as u8;
            if g == 0 {
                continue;
            }
            let (tex, _) = self.env_texture(p);
            let place = cover(screen, p.image.size);
            painter.image(
                tex,
                screen,
                uv_of(screen, place),
                Color32::from_rgba_premultiplied(g, g, g, 0),
            );
        }
        probe_at(ctx, "loadBg", screen, Some(v.load_on));
    }

    /// The start page's background: the fill, the picture (its filters baked in) at its opacity, the overlay; and the
    /// backdrop the open box's glass shows this frame.
    pub(super) fn start_bg(&mut self, painter: &egui::Painter, screen: Rect, v: &EnvBgView) {
        let ctx = painter.ctx().clone();
        let op = fade(&ctx, Id::unique("startBg"), v.start.is_some(), 0.9);
        let back = Color32::from_rgb(START_BACK[0], START_BACK[1], START_BACK[2]);
        painter.rect_filled(screen, 0.0, back);
        let mut card = None;
        if let Some(p) = v.start.clone() {
            let (tex, card_tex) = self.env_texture(&p);
            let boxr = screen.expand(START_INSET);
            let place = cover(boxr, p.image.size);
            let g = (op * 255.0).round() as u8;
            if g > 0 {
                painter.image(
                    tex,
                    boxr,
                    uv_of(boxr, place),
                    Color32::from_rgba_premultiplied(g, g, g, g),
                );
            }
            card = card_tex.map(|t| (t, place, op));
            probe_at(&ctx, &format!("startBg:{}", p.env), screen, Some(op >= 1.0));
        }
        let o = START_OVERLAY;
        painter.rect_filled(
            screen,
            0.0,
            Color32::from_rgba_unmultiplied(
                o[0] as u8,
                o[1] as u8,
                o[2] as u8,
                (o[3] * 255.0).round() as u8,
            ),
        );
        let b = card_base();
        glass::BACKDROP.with(|c| {
            c.set(Some(glass::Backdrop {
                base: Color32::from_rgb(b[0], b[1], b[2]),
                image: card,
            }))
        });
    }
}
