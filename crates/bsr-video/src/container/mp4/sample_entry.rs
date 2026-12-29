use super::box_types::{
    FourCc, CODEC_CONFIGURATIONS, EDITS, EDIT_LIST, MEDIA, MEDIA_HEADER, MEDIA_INFORMATION,
    NO_CONFIGURATION, SAMPLE_DESCRIPTION, SAMPLE_TABLE,
};
use super::boxes::{
    be_u16, be_u32, be_u64, boxes, child, descendant, is_version_1, timescale, BoxRange,
};

const VISUAL_ENTRY_WIDTH_AT: usize = 24;
const VISUAL_ENTRY_HEIGHT_AT: usize = 26;
const VISUAL_ENTRY_BOXES_AT: usize = 78;
const EDITS_READ: usize = 4;

/// A video track's sample entry: the codec, the coded size and the codec's configuration box (avcC, vpcC...).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SampleEntry {
    pub(crate) codec: FourCc,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) config_type: FourCc,
    pub(crate) config: Vec<u8>,
    /// The edit list's media start (s), taken off the presentation times.
    pub(crate) media_start: f64,
    pub(crate) timescale: f64,
}

impl SampleEntry {
    /// `track`'s first sample entry.
    pub(super) fn read(bytes: &[u8], track: BoxRange) -> Option<SampleEntry> {
        let media = child(bytes, track, MEDIA)?;
        let track_timescale =
            f64::from(timescale(bytes, child(bytes, media, MEDIA_HEADER)?)?.max(1));
        let description = descendant(
            bytes,
            media,
            &[MEDIA_INFORMATION, SAMPLE_TABLE, SAMPLE_DESCRIPTION],
        )?;
        // after the version / flags and the entry count
        let entry = *boxes(bytes, description.body + 8, description.end)?.first()?;
        let width = u32::from(be_u16(bytes, entry.body + VISUAL_ENTRY_WIDTH_AT)?);
        let height = u32::from(be_u16(bytes, entry.body + VISUAL_ENTRY_HEIGHT_AT)?);
        let config = boxes(bytes, entry.body + VISUAL_ENTRY_BOXES_AT, entry.end)
            .unwrap_or_default()
            .into_iter()
            .find(|b| CODEC_CONFIGURATIONS.contains(&b.kind));
        Some(SampleEntry {
            codec: entry.kind,
            width,
            height,
            config_type: config.map_or(NO_CONFIGURATION, |c| c.kind),
            config: config
                .map(|c| bytes[c.body..c.end].to_vec())
                .unwrap_or_default(),
            media_start: edit_list_media_start(bytes, track, track_timescale),
            timescale: track_timescale,
        })
    }
}

/// The first edit with a media time: its start in s (an empty edit, -1, only delays the start: not read).
fn edit_list_media_start(bytes: &[u8], track: BoxRange, timescale: f64) -> f64 {
    let Some(list) = descendant(bytes, track, &[EDITS, EDIT_LIST]) else {
        return 0.0;
    };
    let version_1 = is_version_1(bytes, list);
    let count = be_u32(bytes, list.body + 4).unwrap_or(0) as usize;
    let entry_size = if version_1 { 20 } else { 12 };
    for k in 0..count.min(EDITS_READ) {
        let entry = list.body + 8 + k * entry_size;
        // after the segment's duration
        let media_time = if version_1 {
            be_u64(bytes, entry + 8).map(|time| time as i64)
        } else {
            be_u32(bytes, entry + 4).map(|time| i64::from(time as i32))
        };
        match media_time {
            Some(time) if time >= 0 => return time as f64 / timescale,
            Some(_) => {}
            None => break,
        }
    }
    0.0
}
