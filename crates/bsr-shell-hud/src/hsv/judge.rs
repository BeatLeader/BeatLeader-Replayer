use bsr_shell_core::number::{js_min, js_number};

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
        ((value - a) / (b - a)).max(0.0).min(1.0)
    } else {
        0.0
    }
}

fn plain_judgment() -> Judgment {
    Judgment {
        threshold: 0.0,
        text: Some("%s".into()),
        color: WHITE,
        fade: false,
    }
}

fn pick_judgment(list: &[Judgment], total: f64) -> (Judgment, [f64; 4]) {
    let mut judgment = plain_judgment();
    let mut above = plain_judgment();
    if let Some(i) = list
        .iter()
        .position(|candidate| !(candidate.threshold > total))
    {
        judgment = list[i].clone();
        if i > 0 {
            above = list[i - 1].clone();
        }
    }
    let color = if judgment.fade {
        let t = inverse_lerp(judgment.threshold, above.threshold, total);
        [0, 1, 2, 3].map(|k| judgment.color[k] + (above.color[k] - judgment.color[k]) * t)
    } else {
        judgment.color
    };
    (judgment, color)
}

fn judge_segment(list: &Option<Vec<Segment>>, score: f64) -> String {
    let Some(list) = list else {
        return String::new();
    };
    list.iter()
        .find(|segment| score >= segment.threshold)
        .map_or_else(String::new, |segment| {
            segment.text.clone().unwrap_or_default()
        })
}

/// .NET "N<p>" (invariant culture): group separators, half away from zero on the exact value.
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
    // The exact decimal expansion (an f32's fits in 60 fractional digits), rounded by hand.
    let exact = format!("{:.*}", decimals + 160, value.abs());
    let (integer, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = integer
        .bytes()
        .chain(fraction.bytes().take(decimals))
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

/// A trailing '%' reads a space.
fn format_tokens(text: &str, token: &dyn Fn(char) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest: Vec<char> = text.chars().collect();
    let find_percent = |chars: &[char]| chars.iter().position(|&c| c == '%');
    while let Some(at) = find_percent(&rest) {
        out.extend(&rest[..at]);
        if rest.len() == at + 1 {
            rest.push(' ');
        }
        let specifier = rest[at + 1];
        match token(specifier) {
            Some(replacement) => out.push_str(&replacement),
            None => {
                out.push('%');
                out.push(specifier);
            }
        }
        rest = rest[at + 2..].to_vec();
    }
    out.extend(rest);
    out
}

fn judge_time_dependence(
    list: &Option<Vec<Segment>>,
    time_dependence: f64,
    config: &Config,
) -> String {
    let Some(list) = list else {
        return String::new();
    };
    let Some(segment) = list
        .iter()
        .find(|segment| time_dependence >= segment.threshold)
    else {
        return String::new();
    };
    let Some(text) = segment.text.as_deref() else {
        return String::new();
    };
    format_tokens(text, &|specifier| match specifier {
        't' => Some(time_dependence_text(time_dependence, config)),
        '%' => Some("%".into()),
        'n' => Some("\n".into()),
        _ => None,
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
    format_tokens(text, &|specifier| {
        Some(match specifier {
            'b' => js_number(details.before),
            'c' => js_number(details.center),
            'a' => js_number(details.after),
            't' => time_dependence_text(time_dependence, config),
            'B' => judge_segment(&config.before_cut_angle_judgments, details.before),
            'C' => judge_segment(&config.accuracy_judgments, details.center),
            'A' => judge_segment(&config.after_cut_angle_judgments, details.after),
            'T' => {
                judge_time_dependence(&config.time_dependence_judgments, time_dependence, config)
            }
            'd' => {
                off_direction(details.cut_normal, details.note_position, details.cut_point).into()
            }
            's' => js_number(details.total),
            'p' => {
                if details.max > 0.0 || details.total != 0.0 {
                    js_number(((details.total / details.max) * 100.0 + 0.5).floor())
                } else {
                    "NaN".into()
                }
            }
            '%' => "%".into(),
            'n' => "\n".into(),
            _ => return None,
        })
    })
}

fn format_by_mode(config: &Config, text: &str, details: &Details) -> String {
    match config.display_mode {
        DisplayMode::Format => format_judgment(config, text, details),
        DisplayMode::TextOnly => text.to_owned(),
        DisplayMode::Numeric => js_number(details.total),
        DisplayMode::ScoreOnTop => format!("{}\n{text}\n", js_number(details.total)),
        DisplayMode::Directions => format!(
            "{text}\n{}\n",
            off_direction(details.cut_normal, details.note_position, details.cut_point)
        ),
        DisplayMode::None => format!("{text}\n{}\n", js_number(details.total)),
    }
}

pub fn judge(config: &Config, details: &Details) -> (String, [f64; 4]) {
    let judgments = match details.gameplay {
        Some(Gameplay::Normal) => &config.judgments,
        Some(Gameplay::ChainHead) => &config.chain_head_judgments,
        Some(Gameplay::ChainLink) => {
            let fallback = Display {
                text: Some("<u>20</u>".into()),
                color: WHITE,
                kind: None,
            };
            let link = config.chain_link_display.as_ref().unwrap_or(&fallback);
            return (
                format_by_mode(config, link.text.as_deref().unwrap_or(""), details),
                link.color,
            );
        }
        Some(Gameplay::Bomb) | None => return (String::new(), WHITE),
    };
    let (judgment, color) = pick_judgment(judgments.as_deref().unwrap_or(&[]), details.total);
    let text = format_by_mode(config, judgment.text.as_deref().unwrap_or(""), details);
    (text, color)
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
