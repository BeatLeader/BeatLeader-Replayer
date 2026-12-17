use shiguredo_mp4::{
    boxes::{EdtsBox, ElstBox, ElstEntry, FreeBox, MoovBox},
    Encode, FixedPointNumber,
};

use crate::{Error, Result};

/// Offsets shown no sooner than decoded (`ctts` version 0) and an edit list that starts the video at its first frame
/// again: what every player reads, where negative offsets start the video late in some.
pub(crate) fn delay_video(moov: &mut MoovBox, delay: i64) -> Result<()> {
    let trak = moov
        .trak_boxes
        .iter_mut()
        .find(|trak| &trak.mdia_box.hdlr_box.handler_type == b"vide")
        .ok_or(Error::Config("no video track"))?;
    let ctts = trak
        .mdia_box
        .minf_box
        .stbl_box
        .ctts_box
        .as_mut()
        .ok_or(Error::Config("B-frames without composition offsets"))?;
    ctts.version = 0;
    for entry in &mut ctts.entries {
        entry.sample_offset += delay;
    }
    trak.edts_box = Some(EdtsBox {
        elst_box: Some(ElstBox {
            entries: vec![ElstEntry {
                edit_duration: trak.tkhd_box.duration,
                media_time: delay,
                media_rate: FixedPointNumber::new(1, 0),
            }],
        }),
        unknown_boxes: Vec::new(),
    });
    Ok(())
}

/// The head (ftyp, then the room the muxer kept) with `moov` in that room if it fits, else after the media at `end`.
pub(crate) fn place_moov(head: &[u8], moov: Vec<u8>, end: u64) -> Result<Vec<(u64, Vec<u8>)>> {
    let ftyp = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    let room = head.len() - ftyp;
    let mut start = head[..ftyp].to_vec();
    Ok(if moov.len() == room || moov.len() + 8 <= room {
        start.extend_from_slice(&moov);
        start.extend_from_slice(&free(room - moov.len())?);
        vec![(0, start)]
    } else {
        start.extend_from_slice(&free(room)?);
        vec![(0, start), (end, moov)]
    })
}

/// A `free` box of `size` bytes: none, or at least its 8-byte header.
fn free(size: usize) -> Result<Vec<u8>> {
    if size == 0 {
        return Ok(Vec::new());
    }
    let payload = size
        .checked_sub(8)
        .ok_or(Error::Config("no room for a free box"))?;
    Ok(FreeBox {
        payload: vec![0; payload],
    }
    .encode_to_vec()?)
}
