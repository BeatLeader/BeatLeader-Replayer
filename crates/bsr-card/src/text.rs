use crate::fonts::{is_cjk, Family, FontSet, Shaped};

const ELLIPSIS: char = '\u{2026}';

pub struct Line {
    pub shaped: Shaped,
    pub size: f32,
}

impl Line {
    pub fn width(&self) -> f32 {
        self.shaped.width * self.size
    }
}

pub struct Fit {
    pub max_width: f32,
    pub max_size: f32,
    pub min_size: f32,
}

/// One line at the largest size that fits, or None when even `min_size` is too wide.
pub fn fit(fonts: &FontSet, text: &str, family: Family, fit: &Fit) -> Option<Line> {
    let shaped = fonts.shape(text, family);
    let size = if shaped.width > 0.0 {
        (fit.max_width / shaped.width).min(fit.max_size)
    } else {
        fit.max_size
    };
    (size >= fit.min_size).then_some(Line { shaped, size })
}

/// One line, at the largest size that fits or cut with an ellipsis at `min_size`.
pub fn fit_or_ellipsize(fonts: &FontSet, text: &str, family: Family, fitting: &Fit) -> Line {
    fit(fonts, text, family, fitting)
        .unwrap_or_else(|| ellipsized(fonts, text, family, fitting.min_size, fitting.max_width))
}

pub fn ellipsized(fonts: &FontSet, text: &str, family: Family, size: f32, max_width: f32) -> Line {
    let whole = fonts.shape(text, family);
    if whole.width * size <= max_width {
        return Line {
            shaped: whole,
            size,
        };
    }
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
    Line {
        shaped: fonts.shape(&cut(low), family),
        size,
    }
}

/// Two lines broken after the longest first line that fits; the second is cut with an ellipsis.
pub fn two_lines(
    fonts: &FontSet,
    text: &str,
    family: Family,
    size: f32,
    max_width: f32,
) -> (Line, Line) {
    let fits = |end: usize| fonts.shape(text[..end].trim_end(), family).width * size <= max_width;
    let breaks = break_opportunities(text);
    let end = breaks
        .iter()
        .rev()
        .copied()
        .find(|&end| fits(end))
        .or_else(|| {
            text.char_indices()
                .map(|(i, _)| i)
                .skip(1)
                .take_while(|&end| fits(end))
                .last()
        })
        .unwrap_or(text.len());
    let first = Line {
        shaped: fonts.shape(text[..end].trim_end(), family),
        size,
    };
    let second = ellipsized(fonts, text[end..].trim_start(), family, size, max_width);
    (first, second)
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
}
