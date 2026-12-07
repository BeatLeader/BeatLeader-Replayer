//! The recording's ReplayInfo struct: read with the recoveries of early mod versions' files, written, as JSON.

use bsr_shell_core::json::Json;

const LONGEST_STRING: i32 = 300;
const PLATFORM_LENGTHS: [i32; 3] = [6, 5, 8];
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayInfo {
    pub version: String,
    pub game_version: String,
    pub timestamp: String,
    pub player_id: String,
    pub player_name: String,
    pub platform: String,
    pub tracking_system: String,
    pub hmd: String,
    pub controller: String,
    pub hash: String,
    pub song_name: String,
    pub mapper: String,
    pub difficulty: String,
    pub score: i32,
    pub mode: String,
    pub environment: String,
    pub modifiers: String,
    pub jump_distance: f32,
    pub left_handed: bool,
    pub height: f32,
    pub start_time: f32,
    pub fail_time: f32,
    pub speed: f32,
}

impl ReplayInfo {
    fn strings_before_score(&self) -> [(&'static str, &str); 13] {
        [
            ("version", &self.version),
            ("gameVersion", &self.game_version),
            ("timestamp", &self.timestamp),
            ("playerID", &self.player_id),
            ("playerName", &self.player_name),
            ("platform", &self.platform),
            ("trackingSystem", &self.tracking_system),
            ("hmd", &self.hmd),
            ("controller", &self.controller),
            ("hash", &self.hash),
            ("songName", &self.song_name),
            ("mapper", &self.mapper),
            ("difficulty", &self.difficulty),
        ]
    }

    /// Its keys in the struct's order.
    pub fn to_json(&self) -> Json {
        let mut object: Vec<(String, Json)> = self
            .strings_before_score()
            .iter()
            .map(|(key, value)| ((*key).to_owned(), Json::str(value)))
            .collect();
        let number = |value: f32| Json::Num(f64::from(value));
        object.extend([
            ("score".to_owned(), Json::Num(f64::from(self.score))),
            ("mode".to_owned(), Json::str(&self.mode)),
            ("environment".to_owned(), Json::str(&self.environment)),
            ("modifiers".to_owned(), Json::str(&self.modifiers)),
            ("jumpDistance".to_owned(), number(self.jump_distance)),
            ("leftHanded".to_owned(), Json::Bool(self.left_handed)),
            ("height".to_owned(), number(self.height)),
            ("startTime".to_owned(), number(self.start_time)),
            ("failTime".to_owned(), number(self.fail_time)),
            ("speed".to_owned(), number(self.speed)),
        ]);
        Json::Obj(object)
    }

    /// The struct's bytes: strings as i32 byte length + UTF-8.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let string = |out: &mut Vec<u8>, text: &str| {
            out.extend_from_slice(&(text.len() as i32).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        };
        for (_, text) in self.strings_before_score() {
            string(&mut out, text);
        }
        out.extend_from_slice(&self.score.to_le_bytes());
        for text in [&self.mode, &self.environment, &self.modifiers] {
            string(&mut out, text);
        }
        out.extend_from_slice(&self.jump_distance.to_le_bytes());
        out.push(u8::from(self.left_handed));
        for value in [self.height, self.start_time, self.fail_time, self.speed] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }
}

/// A section that does not end within the bytes yet (more may come).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Incomplete;

fn decode_utf8(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes)).into_owned()
}

/// A cursor over the struct; offsets may step back (a negative stored length), never below 0.
struct Reader<'a> {
    bytes: &'a [u8],
    at: i64,
}

impl Reader<'_> {
    fn i32_at(&self, at: i64) -> Result<i32, Incomplete> {
        if at < 0 || at + 4 > self.bytes.len() as i64 {
            return Err(Incomplete);
        }
        let at = at as usize;
        Ok(i32::from_le_bytes(
            self.bytes[at..at + 4].try_into().unwrap(),
        ))
    }

    fn text(&self, from: i64, to: i64) -> Result<String, Incomplete> {
        if to > self.bytes.len() as i64 {
            return Err(Incomplete);
        }
        let from = from.max(0) as usize;
        let to = (to.max(from as i64)) as usize;
        Ok(decode_utf8(&self.bytes[from..to]))
    }

    fn string(&mut self) -> Result<String, Incomplete> {
        loop {
            let length = self.i32_at(self.at)?;
            if !(0..=LONGEST_STRING).contains(&length) {
                // a misaligned read of an early mod's file: skip a byte
                self.at += 1;
                continue;
            }
            let text = self.text(self.at + 4, self.at + 4 + i64::from(length))?;
            self.at += 4 + i64::from(length);
            return Ok(text);
        }
    }

    /// An early mod stored the name's UTF-16 length: the name extends until the next i32 is a platform's length.
    fn name(&mut self) -> Result<String, Incomplete> {
        let length = i64::from(self.i32_at(self.at)?);
        let mut extra = 0;
        if length > 0 {
            while !PLATFORM_LENGTHS.contains(&self.i32_at(self.at + 4 + length + extra)?) {
                extra += 1;
            }
        }
        let start = self.at + 4;
        let name = self.text(start, start.max(start + length + extra))?;
        let next = self.at + 4 + length + extra;
        if next < 0 {
            return Err(Incomplete);
        }
        self.at = next;
        Ok(name)
    }

    fn f32(&mut self) -> Result<f32, Incomplete> {
        if self.at + 4 > self.bytes.len() as i64 {
            return Err(Incomplete);
        }
        let at = self.at as usize;
        self.at += 4;
        Ok(f32::from_le_bytes(
            self.bytes[at..at + 4].try_into().unwrap(),
        ))
    }
}

/// The ReplayInfo struct as bsr-format reads it, with its recoveries of early mod versions' files: a string length
/// outside 0..300 is a misaligned read (skip a byte); a player name whose stored length is short of its bytes is
/// extended until the next i32 is a platform's length (5 / 6 / 8). Returns the info and the offset after it.
pub fn read_info(bytes: &[u8], at: usize) -> Result<(ReplayInfo, usize), Incomplete> {
    let mut reader = Reader {
        bytes,
        at: at as i64,
    };
    let mut info = ReplayInfo {
        version: reader.string()?,
        game_version: reader.string()?,
        timestamp: reader.string()?,
        player_id: reader.string()?,
        player_name: reader.name()?,
        ..ReplayInfo::default()
    };
    for field in [
        &mut info.platform,
        &mut info.tracking_system,
        &mut info.hmd,
        &mut info.controller,
        &mut info.hash,
        &mut info.song_name,
        &mut info.mapper,
        &mut info.difficulty,
    ] {
        *field = reader.string()?;
    }
    info.score = reader.i32_at(reader.at)?;
    reader.at += 4;
    info.mode = reader.string()?;
    info.environment = reader.string()?;
    info.modifiers = reader.string()?;
    info.jump_distance = reader.f32()?;
    if reader.at + 1 > bytes.len() as i64 {
        return Err(Incomplete);
    }
    info.left_handed = bytes[reader.at as usize] != 0;
    reader.at += 1;
    info.height = reader.f32()?;
    info.start_time = reader.f32()?;
    info.fail_time = reader.f32()?;
    info.speed = reader.f32()?;
    Ok((info, reader.at as usize))
}
