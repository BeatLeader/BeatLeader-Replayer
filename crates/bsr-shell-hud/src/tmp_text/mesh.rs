use super::layout::{LaidChar, Layout};
use super::{TmpFont, TmpQuad};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunKind {
    Underline,
    Strikethrough,
    Highlight,
}

fn breaks_runs(code: u32) -> bool {
    code == 10 || code == 11 || code == 13
}

fn max(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::NEG_INFINITY, f64::max)
}

fn min(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::INFINITY, f64::min)
}

impl Layout {
    fn runs(
        &self,
        kind: RunKind,
        on: impl Fn(&LaidChar) -> bool,
        same: impl Fn(&LaidChar, &LaidChar) -> bool,
        out: &mut Vec<(RunKind, Vec<usize>)>,
    ) {
        for line in &self.lines {
            let mut run: Option<Vec<usize>> = None;
            for k in line.first..=line.last {
                let c = &self.chars[k];
                let in_run = on(c) && !breaks_runs(c.code);
                if in_run
                    && run
                        .as_ref()
                        .is_some_and(|run| !same(&self.chars[run[0]], c))
                {
                    out.push((kind, run.take().unwrap()));
                }
                if in_run {
                    run.get_or_insert_with(Vec::new).push(k);
                } else if let Some(run) = run.take() {
                    out.push((kind, run));
                }
            }
            if let Some(run) = run {
                out.push((kind, run));
            }
        }
    }

    /// TMP's DrawUnderlineMesh with the underscore glyph.
    pub fn quads(&self, font: &TmpFont) -> Vec<TmpQuad> {
        let mut runs = Vec::new();
        let underline_id = |c: &LaidChar| c.underline.as_ref().map(|decoration| decoration.id);
        let strikethrough_id =
            |c: &LaidChar| c.strikethrough.as_ref().map(|decoration| decoration.id);
        let highlight_id = |c: &LaidChar| c.highlight.as_ref().map(|highlight| highlight.id);
        self.runs(
            RunKind::Underline,
            |c| c.underline.is_some(),
            |first, c| underline_id(first) == underline_id(c),
            &mut runs,
        );
        self.runs(
            RunKind::Strikethrough,
            |c| c.strikethrough.is_some(),
            |first, c| {
                strikethrough_id(first) == strikethrough_id(c)
                    && first.point_size == c.point_size
                    && (first.baseline - c.baseline).abs() < 1e-6
            },
            &mut runs,
        );
        self.runs(
            RunKind::Highlight,
            |c| c.highlight.is_some(),
            |first, c| highlight_id(first) == highlight_id(c),
            &mut runs,
        );
        let face = &font.face;
        let padding = font.padding;
        let mut highlights: Vec<TmpQuad> = Vec::new();
        let mut lines: Vec<TmpQuad> = Vec::new();
        for (kind, run) in &runs {
            let visible: Vec<&LaidChar> = run
                .iter()
                .map(|&k| &self.chars[k])
                .filter(|c| c.visible)
                .collect();
            let (Some(first), Some(last)) = (visible.first(), visible.last()) else {
                continue;
            };
            // + 0.0 as the page: -0.0 becomes 0.0.
            let x0 = first.corners[0][0].min(first.corners[1][0]) + 0.0;
            let x1 = last.corners[2][0].max(last.corners[3][0]);
            if *kind == RunKind::Highlight {
                let highlight = first.highlight.as_ref().unwrap();
                let [left, right, top, bottom] = highlight.padding;
                let top = max(visible.iter().map(|c| c.ascender)) + top;
                let bottom = min(visible.iter().map(|c| c.descender)) - bottom;
                let (left, right) = (x0 - left, x1 + right);
                let color = highlight.color;
                highlights.insert(
                    0,
                    TmpQuad {
                        corners: [[left, top], [left, bottom], [right, top], [right, bottom]],
                        uv: [0.0; 4],
                        bold: false,
                        color: Some([color[0], color[1], color[2]]),
                        alpha: Some(color[3]),
                        solid: true,
                        font: 0,
                    },
                );
                continue;
            }
            let Some(underscore) = font.underscore else {
                continue;
            };
            let underline = *kind == RunKind::Underline;
            let max_scale = max(visible.iter().map(|c| c.scale));
            let y = if underline {
                min(visible
                    .iter()
                    .map(|c| c.baseline + face.underline_offset * max_scale))
            } else {
                first.baseline + face.strikethrough_offset * first.scale
            };
            let scale = if underline { max_scale } else { first.scale };
            let decoration = if underline {
                first.underline.as_ref()
            } else {
                first.strikethrough.as_ref()
            };
            let half = ((underscore.width / 2.0) * scale).min((x1 - x0) / 2.0);
            let bottom = y - (face.underline_thickness + padding) * scale;
            let top = y + padding * scale;
            let start_padding = padding * if underline { first.scale / scale } else { 1.0 };
            let end_padding = padding * if underline { last.scale / scale } else { 1.0 };
            let v_top = underscore.y - padding;
            let v_bottom = underscore.y + underscore.height + padding;
            let middle = underscore.x + underscore.width / 2.0;
            let (color, alpha) = (
                decoration.and_then(|decoration| decoration.color),
                decoration.and_then(|decoration| decoration.alpha),
            );
            let quad = |left: f64, right: f64, u0: f64, u1: f64| TmpQuad {
                corners: [[left, top], [left, bottom], [right, top], [right, bottom]],
                uv: [u0, v_top, u1, v_bottom],
                bold: false,
                color,
                alpha,
                solid: false,
                font: 0,
            };
            lines.push(quad(x0, x0 + half, underscore.x - start_padding, middle));
            lines.push(quad(
                x0 + half,
                x1 - half,
                middle - middle * 0.001,
                middle + middle * 0.001,
            ));
            lines.push(quad(
                x1 - half,
                x1,
                middle,
                underscore.x + underscore.width + end_padding,
            ));
        }
        let mut quads = highlights;
        quads.extend(lines);
        for c in self.chars.iter().filter(|c| c.visible) {
            let glyph = c.glyph;
            let face_font = font.face_font(c.font);
            let extra = face_font.padding + if c.bold { face_font.bold_padding } else { 0.0 };
            quads.push(TmpQuad {
                corners: c.corners,
                uv: [
                    glyph.x - extra,
                    glyph.y - extra,
                    glyph.x + glyph.width + extra,
                    glyph.y + glyph.height + extra,
                ],
                bold: c.bold,
                color: c.color,
                alpha: c.alpha,
                solid: false,
                font: c.font,
            });
        }
        quads
    }
}
