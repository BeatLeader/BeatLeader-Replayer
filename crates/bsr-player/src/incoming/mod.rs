mod live;
mod map;
mod replay;
use bsr_format::bsor::{
    CustomDataEntry, Frame, FrameReader, FramesLayout, ReplayInfo, ReplaySections,
};
use bsr_format::package::MapFiles;
use bsr_format::zip::ZipStream;

#[derive(Default)]
pub(crate) struct Incoming {
    pub(crate) mode: String,
    pub(crate) difficulty: String,
    pub(crate) info: Option<ReplayInfo>,
    pub(crate) layout: Option<FramesLayout>,
    pub(crate) sections: Option<ReplaySections>,
    pub(crate) custom_data: Vec<CustomDataEntry>,
    pub(crate) reader: FrameReader,
    pub(crate) frames: Vec<Frame>,
    pub(crate) frames_received: usize,
    pub(crate) last_frame_time: Option<f32>,
    pub(crate) frames_complete: bool,
    pub(crate) replay_end: Option<f32>,
    pub(crate) map: MapFiles,
    pub(crate) zip: Option<ZipStream>,
    pub(crate) zip_entries: usize,
    pub(crate) song_name: Option<String>,
    pub(crate) song_sent: usize,
    pub(crate) song_done: bool,
    pub(crate) song_restart: bool,
    pub(crate) live: bool,
    pub(crate) live_rev: u64,
    pub(crate) live_applied: u64,
    pub(crate) live_earliest: Option<f32>,
    /// LevelEndType: 0 Unknown, 1 Clear, 2 Fail, 3 Restart, 4 Quit, 5 Practice.
    pub(crate) live_end_type: Option<i32>,
    pub(crate) live_applies: u32,
    pub(crate) live_last_ms: f64,
    pub(crate) live_max_ms: f64,
    pub(crate) live_last_split: [f64; 5],
}

impl Incoming {
    pub(crate) fn swap_map(&mut self, other: &mut Incoming) {
        std::mem::swap(&mut self.map, &mut other.map);
        std::mem::swap(&mut self.zip, &mut other.zip);
        std::mem::swap(&mut self.zip_entries, &mut other.zip_entries);
        std::mem::swap(&mut self.song_name, &mut other.song_name);
        std::mem::swap(&mut self.song_sent, &mut other.song_sent);
        std::mem::swap(&mut self.song_done, &mut other.song_done);
        std::mem::swap(&mut self.song_restart, &mut other.song_restart);
    }
}

pub(crate) fn audio_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["egg", "ogg", "wav", "mp3"]
        .iter()
        .any(|ext| n.ends_with(ext))
}

pub(crate) fn same_file(a: &str, b: &str) -> bool {
    let tail = |s: &str| {
        s.replace('\\', "/")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    tail(a) == tail(b)
}

impl Incoming {
    pub(crate) fn track_song(&mut self) {
        let wanted: Option<String> = match self.map.info() {
            Some(Ok(info)) if !info.song_filename.is_empty() => Some(info.song_filename),
            _ => None,
        };
        let current: Option<String> = self
            .zip
            .as_ref()
            .and_then(|z| z.current_entry())
            .map(|(n, _)| n.to_owned());
        let present = |w: &str| {
            self.map.entries().iter().any(|e| same_file(&e.name, w))
                || current.as_deref().is_some_and(|n| same_file(n, w))
        };
        if let (Some(name), Some(w)) = (&self.song_name, &wanted) {
            if !same_file(name, w) && present(w) {
                self.song_name = None;
                self.song_sent = 0;
                self.song_restart = true;
            }
        }
        if self.song_name.is_none() {
            let named = wanted.as_deref().filter(|w| present(w));
            let fallback = wanted.is_none() || self.zip.is_none();
            let pick = |n: &str| match named {
                Some(w) => same_file(n, w),
                None => fallback && audio_name(n),
            };
            self.song_name = self
                .map
                .entries()
                .iter()
                .map(|e| e.name.clone())
                .find(|n| pick(n))
                .or_else(|| current.clone().filter(|n| pick(n)));
        }
        self.song_done = self
            .song_name
            .as_ref()
            .is_some_and(|n| self.map.get(n).is_some());
    }
}
