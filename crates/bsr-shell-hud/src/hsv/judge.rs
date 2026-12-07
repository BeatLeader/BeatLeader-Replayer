use std::fmt::Write;

use bsr_shell_core::number::{js_max, js_min, js_number, js_round};

use super::{BadCutType, Config, Display, DisplayMode, Gameplay, Judgment, Segment, WHITE};
use crate::hit_scores::HitKind;

#[derive(Clone, Debug)]
pub struct Details {
    pub gameplay: Option<Gameplay>,
    pub before: f64,
    pub center: f64,
    pub after: f64,
    pub total: f64,
    pub max: f64,
    pub cut_normal: [f64; 3],
    pub note_position: [f64; 3],
    pub cut_point: [f64; 3],
}

fn inverse_lerp(a: f64, b: f64, value: f64) -> f64 {
    if a != b {
        js_min(1.0, js_max(0.0, (value - a) / (b - a)))
    } else {
        0.0
    }
}

/// The judgment `total` falls in: its text and its color, faded toward the one above. Below every threshold: "%s" in
/// white.
fn pick_judgment(list: &[Judgment], total: f64) -> (&str, [f64; 4]) {
    let Some(i) = list
        .iter()
        .position(|candidate| !(candidate.threshold > total))
    else {
        return ("%s", WHITE);
    };
    let judgment = &list[i];
    let text = judgment.text.as_deref().unwrap_or("");
    if !judgment.fade {
        return (text, judgment.color);
    }
    let (above_threshold, above_color) = match i.checked_sub(1) {
        Some(above) => (list[above].threshold, list[above].color),
        None => (0.0, WHITE),
    };
    let t = inverse_lerp(judgment.threshold, above_threshold, total);
    let color = [0, 1, 2, 3].map(|k| judgment.color[k] + (above_color[k] - judgment.color[k]) * t);
    (text, color)
}

fn judge_segment(list: &Option<Vec<Segment>>, score: f64) -> &str {
    list.iter()
        .flatten()
        .find(|segment| score >= segment.threshold)
        .and_then(|segment| segment.text.as_deref())
        .unwrap_or("")
}

/// JS String(n) without an allocation for the integers a cut's points are.
fn push_number(out: &mut String, n: f64) {
    const SAFE_INTEGER: f64 = 9_007_199_254_740_992.0;
    if n.fract() == 0.0 && n.abs() < SAFE_INTEGER {
        let _ = write!(out, "{}", n as i64);
    } else {
        out.push_str(&js_number(n));
    }
}

/// .NET's "N<p>" as the page writes it (toLocaleString in en-US): the shortest round-trip digits rounded half away from
/// zero, group separators.
fn format_n(value: f64, precision: f64) -> String {
    let decimals = precision.clamp(0.0, 100.0) as usize;
    if !value.is_finite() {
        return if value > 0.0 {
            "∞".into()
        } else if value < 0.0 {
            "-∞".into()
        } else {
            "NaN".into()
        };
    }
    // Display writes the shortest round-trip digits, never in exponent form.
    let shortest = value.abs().to_string();
    let (integer, fraction) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let mut digits: Vec<u8> = integer
        .bytes()
        .chain(
            fraction
                .bytes()
                .chain(std::iter::repeat(b'0'))
                .take(decimals),
        )
        .map(|c| c - b'0')
        .collect();
    let rest = &fraction.as_bytes()[decimals.min(fraction.len())..];
    if rest.first().is_some_and(|&c| c >= b'5') {
        let mut k = digits.len();
        loop {
            if k == 0 {
                digits.insert(0, 1);
                break;
            }
            k -= 1;
            if digits[k] == 9 {
                digits[k] = 0;
            } else {
                digits[k] += 1;
                break;
            }
        }
    }
    let integer_length = digits.len() - decimals;
    let text = |digits: &[u8]| -> String { digits.iter().map(|d| (d + b'0') as char).collect() };
    let mut grouped = String::new();
    for (i, ch) in text(&digits[..integer_length]).chars().enumerate() {
        if i > 0 && (integer_length - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let zero = digits.iter().all(|&d| d == 0);
    let sign = if value < 0.0 && !zero { "-" } else { "" };
    if decimals > 0 {
        format!("{sign}{grouped}.{}", text(&digits[integer_length..]))
    } else {
        format!("{sign}{grouped}")
    }
}

/// In f32, as HSV computes it.
fn time_dependence_text(time_dependence: f64, config: &Config) -> String {
    let scale = (10f64.powf(config.time_dependence_decimal_offset)) as f32 as f64;
    format_n(
        (time_dependence * scale) as f32 as f64,
        config.time_dependence_decimal_precision,
    )
}

/// HSV's '%' loop: `token` writes a specifier's replacement and answers whether it knows the specifier ("%<specifier>"
/// stays otherwise). A trailing '%' reads a space.
fn format_tokens(text: &str, token: impl Fn(char, &mut String) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let specifier = after.chars().next();
        let letter = specifier.unwrap_or(' ');
        if !token(letter, &mut out) {
            out.push('%');
            out.push(letter);
        }
        rest = &after[specifier.map_or(0, char::len_utf8)..];
    }
    out.push_str(rest);
    out
}

fn judge_time_dependence(
    list: &Option<Vec<Segment>>,
    time_dependence: f64,
    config: &Config,
) -> String {
    let Some(segment) = list
        .iter()
        .flatten()
        .find(|segment| time_dependence >= segment.threshold)
    else {
        return String::new();
    };
    let Some(text) = segment.text.as_deref() else {
        return String::new();
    };
    format_tokens(text, |specifier, out| {
        match specifier {
            't' => out.push_str(&time_dependence_text(time_dependence, config)),
            '%' => out.push('%'),
            'n' => out.push('\n'),
            _ => return false,
        }
        true
    })
}

/// The same double as JS Math.sqrt(2) / 2.
const HALF_SQRT_2: f64 = std::f64::consts::SQRT_2 / 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Up,
    UpRight,
    Right,
    DownRight,
    Down,
    DownLeft,
    Left,
    UpLeft,
}

impl Direction {
    const CLOCKWISE: [Direction; 8] = [
        Direction::Up,
        Direction::UpRight,
        Direction::Right,
        Direction::DownRight,
        Direction::Down,
        Direction::DownLeft,
        Direction::Left,
        Direction::UpLeft,
    ];

    fn opposite(self) -> Direction {
        Direction::CLOCKWISE[(self as usize + 4) % 8]
    }

    fn arrow(self) -> &'static str {
        match self {
            Direction::Up => "↑",
            Direction::UpRight => "↗",
            Direction::Right => "→",
            Direction::DownRight => "↘",
            Direction::Down => "↓",
            Direction::DownLeft => "↙",
            Direction::Left => "←",
            Direction::UpLeft => "↖",
        }
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn off_direction(
    cut_normal: [f64; 3],
    note_position: [f64; 3],
    cut_point: [f64; 3],
) -> &'static str {
    let normals = [
        (Direction::Down, [0.0, -1.0, 0.0]),
        (Direction::DownLeft, [-HALF_SQRT_2, -HALF_SQRT_2, 0.0]),
        (Direction::Left, [-1.0, 0.0, 0.0]),
        (Direction::UpLeft, [-HALF_SQRT_2, HALF_SQRT_2, 0.0]),
    ];
    let mut best = f64::NEG_INFINITY;
    let mut closest = None;
    for (direction, normal) in normals {
        let alignment = dot(cut_normal, normal).abs();
        if !(alignment > best) {
            continue;
        }
        best = alignment;
        closest = Some((direction, normal));
    }
    let Some((direction, normal)) = closest else {
        return "";
    };
    let to_note = [
        note_position[0] - cut_point[0],
        note_position[1] - cut_point[1],
        note_position[2] - cut_point[2],
    ];
    let toward = if dot(normal, to_note) > 0.0 {
        direction
    } else {
        direction.opposite()
    };
    toward.arrow()
}

fn format_judgment(config: &Config, text: &str, details: &Details) -> String {
    let time_dependence = details.cut_normal[2].abs();
    format_tokens(text, |specifier, out| {
        match specifier {
            'b' => push_number(out, details.before),
            'c' => push_number(out, details.center),
            'a' => push_number(out, details.after),
            't' => out.push_str(&time_dependence_text(time_dependence, config)),
            'B' => out.push_str(judge_segment(
                &config.before_cut_angle_judgments,
                details.before,
            )),
            'C' => out.push_str(judge_segment(&config.accuracy_judgments, details.center)),
            'A' => out.push_str(judge_segment(
                &config.after_cut_angle_judgments,
                details.after,
            )),
            'T' => out.push_str(&judge_time_dependence(
                &config.time_dependence_judgments,
                time_dependence,
                config,
            )),
            'd' => out.push_str(off_direction(
                details.cut_normal,
                details.note_position,
                details.cut_point,
            )),
            's' => push_number(out, details.total),
            'p' if details.max > 0.0 || details.total != 0.0 => {
                push_number(out, js_round((details.total / details.max) * 100.0))
            }
            'p' => out.push_str("NaN"),
            '%' => out.push('%'),
            'n' => out.push('\n'),
            _ => return false,
        }
        true
    })
}

fn format_by_mode(config: &Config, text: &str, details: &Details) -> String {
    let total = || {
        let mut out = String::new();
        push_number(&mut out, details.total);
        out
    };
    match config.display_mode {
        DisplayMode::Format => format_judgment(config, text, details),
        DisplayMode::TextOnly => text.to_owned(),
        DisplayMode::Numeric => total(),
        DisplayMode::ScoreOnTop => format!("{}\n{text}\n", total()),
        DisplayMode::Directions => format!(
            "{text}\n{}\n",
            off_direction(details.cut_normal, details.note_position, details.cut_point)
        ),
        DisplayMode::None => format!("{text}\n{}\n", total()),
    }
}

pub fn judge(config: &Config, details: &Details) -> (String, [f64; 4]) {
    let judgments = match details.gameplay {
        Some(Gameplay::Normal) => &config.judgments,
        Some(Gameplay::ChainHead) => &config.chain_head_judgments,
        Some(Gameplay::ChainLink) => {
            let (text, color) = config
                .chain_link_display
                .as_ref()
                .map_or(("<u>20</u>", WHITE), |link| {
                    (link.text.as_deref().unwrap_or(""), link.color)
                });
            return (format_by_mode(config, text, details), color);
        }
        Some(Gameplay::Bomb) | None => return (String::new(), WHITE),
    };
    let (text, color) = pick_judgment(judgments.as_deref().unwrap_or(&[]), details.total);
    (format_by_mode(config, text, details), color)
}

pub fn pick_display(
    config: &Config,
    kind: HitKind,
    saber_type_ok: bool,
    ordinal: f64,
    random: f64,
) -> Option<&Display> {
    let missed = kind == HitKind::Miss;
    let list: Vec<&Display> = if missed {
        config.miss_displays.iter().flatten().collect()
    } else {
        let wanted = match (kind, saber_type_ok) {
            (HitKind::Bomb, _) => BadCutType::Bomb,
            (_, true) => BadCutType::WrongDirection,
            (_, false) => BadCutType::WrongColor,
        };
        config
            .bad_cut_displays
            .iter()
            .flatten()
            .filter(|display| display.kind == Some(wanted) || display.kind == Some(BadCutType::All))
            .collect()
    };
    if list.is_empty() {
        return None;
    }
    let randomize = if missed {
        config.randomize_miss_displays
    } else {
        config.randomize_bad_cut_displays
    };
    let count = list.len() as f64;
    let index = if randomize {
        js_min(count - 1.0, (random * count).floor())
    } else {
        ordinal % count
    };
    // JS list[index] is undefined unless the index is a whole number in range.
    (index >= 0.0 && index.fract() == 0.0).then(|| list[index as usize])
}
