use tiny_skia::{Path, PathBuilder, Pixmap};

use crate::colors::Rgb;
use crate::fonts::FontSet;
use crate::layout::{Shadow, View};
use crate::raster::{self, to_byte, Coverage, Soft};
use crate::text::Line;

/// A text element: its runs' outlines in device px with their opacities, under the element's text shadows.
pub(crate) struct Text<'a> {
    fonts: &'a FontSet,
    view: View,
    shadows: &'static [Shadow],
    color: [f32; 3],
    inks: Vec<Ink>,
}

struct Ink {
    path: Path,
    opacity: f32,
    /// Glyphs get the glyph gamma, icons don't.
    glyphs: bool,
}

impl<'a> Text<'a> {
    pub(crate) fn new(fonts: &'a FontSet, view: &View, shadows: &'static [Shadow]) -> Text<'a> {
        Text {
            fonts,
            view: *view,
            shadows,
            color: [1.0; 3],
            inks: Vec::new(),
        }
    }

    pub(crate) fn colored(mut self, color: Rgb) -> Text<'a> {
        self.color = color.to_unit();
        self
    }

    /// `line` with its pen at `x` CSS px on the `baseline` (device px).
    pub(crate) fn push(&mut self, line: &Line, x: f32, baseline: f32, opacity: f32) {
        if line.shaped.is_empty() {
            return;
        }
        let mut path = PathBuilder::new();
        line.shaped.append_to(
            self.fonts,
            &mut path,
            self.view.px(x),
            baseline,
            self.view.px(line.size),
        );
        if let Some(path) = path.finish() {
            self.inks.push(Ink {
                path,
                opacity,
                glyphs: true,
            });
        }
    }

    /// An icon in the text's colour (device px).
    pub(crate) fn push_shape(&mut self, path: Path, opacity: f32) {
        self.inks.push(Ink {
            path,
            opacity,
            glyphs: false,
        });
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap) {
        let Some(bounds) = super::bounds_of(self.inks.iter().map(|ink| &ink.path)) else {
            return;
        };
        let width = canvas.width() as usize;
        for shadow in self.shadows.iter().rev() {
            let sigma = self.view.px(shadow.blur / 2.0);
            let mut soft = Soft::new(bounds, sigma, if shadow.blur >= 8.0 { 4 } else { 1 });
            for ink in &self.inks {
                soft.add(&ink.path, ink.opacity);
            }
            soft.blur(sigma);
            soft.shade(
                canvas.data_mut(),
                width,
                self.view.px(shadow.y),
                shadow.alpha,
                |_, _| 1.0,
            );
        }
        let gamma = raster::glyph_gamma(self.color);
        let linear: [u8; 256] = std::array::from_fn(|i| i as u8);
        for ink in &self.inks {
            let table = if ink.glyphs { &gamma } else { &linear };
            fill_glyphs(canvas, &ink.path, self.color, ink.opacity, table);
        }
    }
}

/// Glyphs in `color` at `opacity` over the premultiplied canvas, through the glyph `gamma`.
fn fill_glyphs(canvas: &mut Pixmap, path: &Path, color: [f32; 3], opacity: f32, gamma: &[u8; 256]) {
    let Some(coverage) = Coverage::new(path, canvas.width(), canvas.height()) else {
        return;
    };
    let width = canvas.width() as usize;
    let mask_width = coverage.mask.width() as usize;
    let pixels = canvas.data_mut();
    for (row, values) in coverage.mask.data().chunks_exact(mask_width).enumerate() {
        let start = ((coverage.top + row) * width + coverage.left) * 4;
        for (pixel, &value) in pixels[start..][..mask_width * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(values)
        {
            if value == 0 {
                continue;
            }
            let alpha = f32::from(gamma[usize::from(value)]) / 255.0 * opacity;
            for (channel, target) in pixel.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
                let current = f32::from(*channel);
                *channel = to_byte(current + alpha * (target * 255.0 - current));
            }
        }
    }
}
