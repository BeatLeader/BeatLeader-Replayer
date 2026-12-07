//! The recording and the menu movement walked as their bytes come.

use super::{
    f32_at, player_calls, walk_sections, PlayerCall, SectionData, SectionType, UnknownSection,
    FRAME_SIZE,
};

/// A load's walk of the recording as its bytes come: how many it received, the section a message's end cut.
#[derive(Clone, Debug, Default)]
pub struct FeedBuffer {
    pub received: usize,
    carry: Vec<u8>,
}

impl FeedBuffer {
    /// `from`: the bytes' offset in the recording. The calls for the sections that end within what came (None: nothing
    /// new); an unknown section loses what was carried.
    pub fn push(
        &mut self,
        bytes: &[u8],
        from: usize,
    ) -> Result<Option<Vec<PlayerCall>>, UnknownSection> {
        if from + bytes.len() <= self.received {
            return Ok(None);
        }
        let bytes = &bytes[self.received.saturating_sub(from)..];
        self.received += bytes.len();
        let mut all = std::mem::take(&mut self.carry);
        all.extend_from_slice(bytes);
        let walk = walk_sections(&all, 0)?;
        if walk.used < all.len() {
            self.carry = all[walk.used..].to_vec();
        }
        Ok(Some(player_calls(&all, &walk.sections)))
    }
}

/// s: the streamer's clock went back this far (the game restarted).
const MENU_CLOCK_BACK: f64 = 5.0;

/// The menu movement on the menu's own clock: the first message's first frame at 1 s.
#[derive(Clone, Debug, Default)]
pub struct MenuBuffer {
    t0: Option<f64>,
    last_raw: Option<f64>,
    pub first_time: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuPush {
    /// Each menu section's records, rebased, in order.
    pub frames: Vec<Vec<u8>>,
    /// The streamer's clock went back (the game restarted): a new menu load from this message.
    pub restart: bool,
}

impl MenuBuffer {
    pub fn push(&mut self, bytes: &[u8]) -> Result<MenuPush, UnknownSection> {
        let mut out = MenuPush {
            frames: Vec::new(),
            restart: false,
        };
        for section in walk_sections(bytes, 0)?.sections {
            let SectionData::Frames {
                count,
                records,
                times: Some((first, last)),
            } = section.data
            else {
                continue;
            };
            if section.kind != SectionType::Menu || count == 0 {
                continue;
            }
            let (first, last) = (f64::from(first), f64::from(last));
            if self
                .last_raw
                .is_some_and(|raw| first < raw - MENU_CLOCK_BACK)
            {
                out.restart = true;
                return Ok(out);
            }
            let t0 = *self.t0.get_or_insert(first);
            self.last_raw = Some(last);
            out.frames
                .push(rebase_frames(&bytes[records..section.end], t0));
            self.first_time.get_or_insert(first - t0 + 1.0);
        }
        Ok(out)
    }
}

/// A copy with the times on the menu's own clock: the streamer's realtime seconds less `t0`, plus 1 (a replay drops
/// frames at time 0).
pub fn rebase_frames(records: &[u8], t0: f64) -> Vec<u8> {
    let mut out = records.to_vec();
    let mut at = 0;
    while at + FRAME_SIZE <= out.len() {
        let time = f64::from(f32_at(&out, at)) - t0 + 1.0;
        out[at..at + 4].copy_from_slice(&(time as f32).to_le_bytes());
        at += FRAME_SIZE;
    }
    out
}
