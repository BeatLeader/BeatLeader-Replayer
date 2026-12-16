use crate::fonts::{is_cjk, Family, FontSet, Shaped};

const ELLIPSIS: char = '\u{2026}';

/// Shaped text at `size` CSS px.
pub(crate) struct Line {
    pub(crate) shaped: Shaped,
    pub(crate) size: f32,
}

impl Line {
    pub(crate) fn new(fonts: &FontSet, text: &str, family: Family, size: f32) -> Line {
        Line {
            shaped: fonts.shape(text, family),
            size,
        }
    }

    pub(crate) fn width(&self) -> f32 {
        self.shaped.width * self.size
    }
}

/// The largest of `max`, `max - 0.5`, ... `min` CSS px at which `width_em` ems fit `max_width` (widths round to whole
/// px: at most `max_width + 0.5`); `min` and false when none does.
pub(crate) fn fit_size(width_em: f32, max_width: f32, (max, min): (f32, f32)) -> (f32, bool) {
    let mut size = max;
    while size >= min {
        if width_em * size < max_width + 0.5 {
            return (size, true);
        }
        size -= 0.5;
    }
    (min, false)
}

/// One line, cut with an ellipsis if it overflows `max_width`.
pub(crate) fn ellipsized(
    fonts: &FontSet,
    text: &str,
    family: Family,
    size: f32,
    max_width: f32,
) -> Line {
    let whole = Line::new(fonts, text, family, size);
    if whole.width() <= max_width {
        return whole;
    }
    with_ellipsis(fonts, text, family, size, max_width)
}

/// The longest start of `text` that fits `max_width` with an ellipsis after it.
fn with_ellipsis(fonts: &FontSet, text: &str, family: Family, size: f32, max_width: f32) -> Line {
    let cut = |chars: usize| {
        let end = text
            .char_indices()
            .nth(chars)
            .map_or(text.len(), |(i, _)| i);
        format!("{}{ELLIPSIS}", text[..end].trim_end())
    };
    let fits = |chars: usize| fonts.shape(&cut(chars), family).width * size <= max_width;
    let (mut low, mut high) = (0, text.chars().count());
    while low < high {
        let middle = (low + high).div_ceil(2);
        if fits(middle) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    Line::new(fonts, &cut(low), family, size)
}

/// Text in at most two lines.
pub(crate) struct Clamped {
    pub(crate) lines: Vec<Line>,
    /// The width (CSS px) of the ellipsis ending the last line; the line is aligned without it.
    pub(crate) ellipsis: f32,
}

impl Clamped {
    /// The width line `i` is aligned by.
    pub(crate) fn align_width(&self, i: usize) -> f32 {
        let width = self.lines[i].width();
        if i + 1 == self.lines.len() {
            width - self.ellipsis
        } else {
            width
        }
    }
}

/// Wrapped into at most two lines: each breaks after its last word that fits, and the second
/// ends with an ellipsis when text is left over.
pub(crate) fn clamped(
    fonts: &FontSet,
    text: &str,
    family: Family,
    size: f32,
    max_width: f32,
) -> Clamped {
    let text = text.trim();
    let (first, rest) = wrap(fonts, text, family, size, max_width);
    let first = Line::new(fonts, first, family, size);
    if rest.is_empty() {
        return Clamped {
            lines: vec![first],
            ellipsis: 0.0,
        };
    }
    let (second, left) = wrap(fonts, rest, family, size, max_width);
    if left.is_empty() {
        return Clamped {
            lines: vec![first, Line::new(fonts, second, family, size)],
            ellipsis: 0.0,
        };
    }
    Clamped {
        lines: vec![first, with_ellipsis(fonts, second, family, size, max_width)],
        ellipsis: fonts.shape(&ELLIPSIS.to_string(), family).width * size,
    }
}

/// The first line of `text` and what is left after it.
fn wrap<'t>(
    fonts: &FontSet,
    text: &'t str,
    family: Family,
    size: f32,
    max_width: f32,
) -> (&'t str, &'t str) {
    let fits = |end: usize| fonts.shape(text[..end].trim_end(), family).width * size <= max_width;
    if fits(text.len()) {
        return (text, "");
    }
    let end = break_opportunities(text)
        .into_iter()
        .rev()
        .find(|&end| fits(end))
        .or_else(|| {
            text.char_indices()
                .map(|(i, _)| i)
                .skip(1)
                .take_while(|&end| fits(end))
                .last()
        })
        .unwrap_or_else(|| text.char_indices().nth(1).map_or(text.len(), |(i, _)| i));
    (text[..end].trim_end(), text[end..].trim_start())
}

/// Byte offsets where a line may end: after spaces and around CJK characters.
fn break_opportunities(text: &str) -> Vec<usize> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    chars
        .windows(2)
        .filter(|pair| {
            let (before, after) = (pair[0].1, pair[1].1);
            (before.is_whitespace() && !after.is_whitespace()) || is_cjk(before) || is_cjk(after)
        })
        .map(|pair| pair[1].0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_after_spaces_and_around_cjk() {
        assert_eq!(break_opportunities("ab cd  ef"), [3, 7]);
        assert_eq!(break_opportunities("aレッ"), [1, 4]);
    }

    #[test]
    fn fit_steps_by_half_px() {
        assert_eq!(fit_size(10.0, 250.0, (26.0, 14.0)), (25.0, true));
        assert_eq!(fit_size(20.0, 250.0, (26.0, 14.0)), (14.0, false));
        assert_eq!(fit_size(1.0, 250.0, (26.0, 14.0)), (26.0, true));
    }
}
