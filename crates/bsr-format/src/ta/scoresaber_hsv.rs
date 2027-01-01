//! ScoreSaber's replay codec for a HitScoreVisualizer profile, the `scoresaber.hsv-config` extension. Released TA
//! plugins stream the player's profile in it (newer ones send the file itself as `ta.hsv-profile`), and TARF
//! recordings converted from such streams keep it as a source extension. Read here as the profile's JSON.

use bsr_shell_core::json::{object, Json, Object};

pub const EXTENSION: &str = "scoresaber.hsv-config";
const MAX_PAYLOAD: usize = 1 << 20;
const DISPLAY_MODES: [&str; 6] = [
    "None",
    "Format",
    "TextOnly",
    "Numeric",
    "ScoreOnTop",
    "Directions",
];
const BAD_CUT_TYPES: [&str; 4] = ["All", "WrongDirection", "WrongColor", "Bomb"];

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, length: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(length)?;
        let bytes = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn ushort(&mut self) -> Option<u16> {
        let bytes = self.take(2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn float(&mut self) -> Option<f64> {
        let bytes = self.take(4)?;
        let value = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        value.is_finite().then_some(f64::from(value))
    }

    fn text(&mut self) -> Option<Json> {
        let length = usize::from(self.ushort()?);
        let text = std::str::from_utf8(self.take(length)?).ok()?;
        Some(Json::str(text))
    }

    /// Four bytes; the alpha byte is read past, as the game draws HSV's texts opaque (ChroViewer does the same).
    fn color(&mut self) -> Option<Json> {
        let bytes = self.take(4)?;
        let channel = |byte: u8| Json::Num(f64::from(byte) / 255.0);
        Some(Json::Arr(vec![
            channel(bytes[0]),
            channel(bytes[1]),
            channel(bytes[2]),
            Json::Num(1.0),
        ]))
    }

    fn vector(&mut self) -> Option<Json> {
        Some(Json::object([
            ("x", Json::Num(self.float()?)),
            ("y", Json::Num(self.float()?)),
            ("z", Json::Num(self.float()?)),
        ]))
    }

    fn list(&mut self, mut read: impl FnMut(&mut Self) -> Option<Json>) -> Option<Vec<Json>> {
        let count = self.byte()?;
        (0..count).map(|_| read(self)).collect()
    }

    fn judgment(&mut self) -> Option<Json> {
        let threshold = Json::Num(f64::from(self.ushort()?));
        let text = self.text()?;
        let color = self.color()?;
        let fade = Json::Bool(self.byte()? != 0);
        Some(Json::object([
            ("threshold", threshold),
            ("text", text),
            ("color", color),
            ("fade", fade),
        ]))
    }

    fn segment(&mut self) -> Option<Json> {
        let threshold = Json::Num(f64::from(self.ushort()?));
        Some(Json::object([
            ("threshold", threshold),
            ("text", self.text()?),
        ]))
    }

    fn time_segment(&mut self) -> Option<Json> {
        let threshold = Json::Num(self.float()?);
        Some(Json::object([
            ("threshold", threshold),
            ("text", self.text()?),
        ]))
    }

    fn display(&mut self) -> Option<Json> {
        let text = self.text()?;
        Some(Json::object([("text", text), ("color", self.color()?)]))
    }

    fn bad_cut(&mut self) -> Option<Json> {
        let text = self.text()?;
        let color = self.color()?;
        let kind = BAD_CUT_TYPES.get(usize::from(self.byte()?))?;
        Some(Json::object([
            ("text", text),
            ("color", color),
            ("type", Json::str(kind)),
        ]))
    }
}

/// HSV's `ChainHeadJudgment.Default`, which its 3.4 migration adds to a profile without chain head judgments.
fn default_chain_head() -> Json {
    Json::object([
        ("threshold", Json::Num(0.0)),
        ("text", Json::str("%s")),
        ("color", Json::Arr(vec![Json::Num(1.0); 4])),
        ("fade", Json::Bool(false)),
    ])
}

/// The profile as HSV's JSON; None for a payload that is not a whole version 3 profile with judgments.
pub fn profile_json(payload: &[u8]) -> Option<String> {
    if payload.is_empty() || payload.len() > MAX_PAYLOAD {
        return None;
    }
    let mut reader = Reader {
        bytes: payload,
        at: 0,
    };
    let (major, minor, patch) = (reader.byte()?, reader.byte()?, reader.byte()?);
    if major != 3 {
        return None;
    }
    let display_mode = DISPLAY_MODES.get(usize::from(reader.byte()?))?;
    let flags = reader.byte()?;
    let fixed_position = if flags & 1 != 0 {
        Some(reader.vector()?)
    } else {
        None
    };
    let target_position_offset = if flags & 2 != 0 {
        Some(reader.vector()?)
    } else {
        None
    };
    let time_precision = reader.byte()?;
    let time_offset = reader.byte()?;
    let judgments = reader.list(Reader::judgment)?;
    let chain_heads = reader.list(Reader::judgment)?;
    let chain_link = if flags & 16 != 0 {
        Some(reader.display()?)
    } else {
        None
    };
    let before = reader.list(Reader::segment)?;
    let accuracy = reader.list(Reader::segment)?;
    let after = reader.list(Reader::segment)?;
    let time = reader.list(Reader::time_segment)?;
    let bad_cuts = reader.list(Reader::bad_cut)?;
    let misses = reader.list(Reader::display)?;
    if reader.at != payload.len() || judgments.is_empty() {
        return None;
    }

    let mut out: Object = object([
        ("majorVersion", Json::Num(f64::from(major))),
        ("minorVersion", Json::Num(f64::from(minor))),
        ("patchVersion", Json::Num(f64::from(patch))),
        ("displayMode", Json::str(display_mode)),
    ]);
    let mut put = |key: &str, value: Json| out.push((key.to_owned(), value));
    if let Some(position) = fixed_position {
        put("fixedPosition", position);
    }
    if let Some(offset) = target_position_offset {
        put("targetPositionOffset", offset);
    }
    put("judgments", Json::Arr(judgments));
    put(
        "chainHeadJudgments",
        Json::Arr(if chain_heads.is_empty() {
            vec![default_chain_head()]
        } else {
            chain_heads
        }),
    );
    if let Some(display) = chain_link {
        put("chainLinkDisplay", display);
    }
    // An empty list is left out, so the profile reads as one that never set it
    for (key, list) in [
        ("beforeCutAngleJudgments", before),
        ("accuracyJudgments", accuracy),
        ("afterCutAngleJudgments", after),
    ] {
        if !list.is_empty() {
            put(key, Json::Arr(list));
        }
    }
    put(
        "timeDependenceDecimalPrecision",
        Json::Num(f64::from(time_precision)),
    );
    put(
        "timeDependenceDecimalOffset",
        Json::Num(f64::from(time_offset)),
    );
    for (key, list) in [
        ("timeDependenceJudgments", time),
        ("badCutDisplays", bad_cuts),
        ("missDisplays", misses),
    ] {
        if !list.is_empty() {
            put(key, Json::Arr(list));
        }
    }
    Some(Json::Obj(out).stringify())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_shell_core::json;

    fn text(out: &mut Vec<u8>, value: &str) {
        out.extend((value.len() as u16).to_le_bytes());
        out.extend(value.as_bytes());
    }

    fn judgment(out: &mut Vec<u8>, threshold: u16, value: &str, rgba: [u8; 4], fade: bool) {
        out.extend(threshold.to_le_bytes());
        text(out, value);
        out.extend(rgba);
        out.push(u8::from(fade));
    }

    fn payload() -> Vec<u8> {
        let mut out = vec![3, 4, 0, 1, 1 | 16];
        [0.0f32, 1.5, 7.0]
            .iter()
            .for_each(|c| out.extend(c.to_le_bytes()));
        out.extend([1, 2]);
        out.push(2);
        judgment(&mut out, 115, "%BFantastic%A", [255, 255, 255, 0], false);
        judgment(&mut out, 0, "%s", [255, 0, 0, 255], true);
        out.push(0);
        text(&mut out, "<u>20</u>");
        out.extend([0, 0, 255, 255]);
        out.push(1);
        out.extend(70u16.to_le_bytes());
        text(&mut out, "+");
        out.extend([0, 0]);
        out.push(1);
        out.extend(0.25f32.to_le_bytes());
        text(&mut out, "%t");
        out.push(1);
        text(&mut out, "X");
        out.extend([255, 0, 0, 255]);
        out.push(3);
        out.push(0);
        out
    }

    #[test]
    fn decodes_a_profile() {
        let value = json::parse(&profile_json(&payload()).unwrap()).unwrap();
        let num = |value: Option<&Json>| value.and_then(Json::as_f64);

        assert_eq!(num(value.get("minorVersion")), Some(4.0));
        assert_eq!(
            value.get("displayMode").and_then(Json::as_str),
            Some("Format")
        );
        assert_eq!(
            num(value.get("fixedPosition").and_then(|v| v.get("y"))),
            Some(1.5)
        );
        assert!(value.get("targetPositionOffset").is_none());

        let judgments = value.get("judgments").and_then(Json::as_array).unwrap();
        assert_eq!(judgments.len(), 2);
        assert_eq!(
            judgments[0].get("text").and_then(Json::as_str),
            Some("%BFantastic%A")
        );
        assert_eq!(
            judgments[0].get("color"),
            Some(&Json::Arr(vec![Json::Num(1.0); 4]))
        );
        assert_eq!(judgments[1].get("fade"), Some(&Json::Bool(true)));

        // no chain head judgments: HSV's default, as its 3.4 migration adds it
        let heads = value
            .get("chainHeadJudgments")
            .and_then(Json::as_array)
            .unwrap();
        assert_eq!(heads[0].get("text").and_then(Json::as_str), Some("%s"));
        assert_eq!(
            value
                .get("chainLinkDisplay")
                .and_then(|v| v.get("text"))
                .and_then(Json::as_str),
            Some("<u>20</u>")
        );
        assert!(value.get("accuracyJudgments").is_none());
        assert_eq!(num(value.get("timeDependenceDecimalOffset")), Some(2.0));
        assert_eq!(
            num(value
                .get("timeDependenceJudgments")
                .and_then(|v| v.as_array()?.first()?.get("threshold"))),
            Some(0.25)
        );
        assert_eq!(
            value
                .get("badCutDisplays")
                .and_then(|v| v.as_array()?.first()?.get("type"))
                .and_then(Json::as_str),
            Some("Bomb")
        );
        assert!(value.get("missDisplays").is_none());
    }

    #[test]
    fn refuses_what_is_not_a_whole_profile() {
        let whole = payload();
        assert_eq!(profile_json(&whole[..whole.len() - 1]), None);
        assert_eq!(profile_json(&[whole.as_slice(), &[0]].concat()), None);
        let mut other_version = whole.clone();
        other_version[0] = 2;
        assert_eq!(profile_json(&other_version), None);
        let mut unknown_mode = whole;
        unknown_mode[3] = 6;
        assert_eq!(profile_json(&unknown_mode), None);
        assert_eq!(profile_json(&[]), None);
    }
}
