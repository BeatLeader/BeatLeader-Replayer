#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rgb(pub(crate) u8, pub(crate) u8, pub(crate) u8);

pub(crate) const DEFAULT_LEFT_COLOR: Rgb = Rgb(250, 20, 255);
pub(crate) const DEFAULT_RIGHT_COLOR: Rgb = Rgb(128, 0, 255);

impl Rgb {
    pub(crate) const WHITE: Rgb = Rgb(255, 255, 255);

    /// `#rrggbb`, or `#rrggbbaa` without its alpha.
    pub(crate) fn parse_hex(text: &str) -> Option<Rgb> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 && hex.len() != 8 {
            return None;
        }
        let channel = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        Some(Rgb(channel(0)?, channel(2)?, channel(4)?))
    }

    pub(crate) fn parse_or(text: Option<&str>, default: Rgb) -> Rgb {
        text.and_then(Rgb::parse_hex).unwrap_or(default)
    }

    pub(crate) fn channels(self) -> [u8; 3] {
        [self.0, self.1, self.2]
    }

    /// Each channel from 0 to 1.
    pub(crate) fn to_unit(self) -> [f32; 3] {
        self.channels().map(|channel| f32::from(channel) / 255.0)
    }
}
