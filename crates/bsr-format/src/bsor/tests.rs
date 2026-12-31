use super::*;

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as i32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn sample() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&MAGIC.to_le_bytes());
    b.push(1);
    b.push(SECTION_INFO);
    for s in ["0.9.0", "1.40.8", "1700000000", "76561198000000000"] {
        put_str(&mut b, s);
    }
    // name length written short (2 instead of 4 bytes)
    b.extend_from_slice(&2i32.to_le_bytes());
    b.extend_from_slice("Né".as_bytes());
    b.extend_from_slice(b"x");
    put_str(&mut b, "steam");
    for s in [
        "Oculus",
        "Quest 3",
        "Touch",
        "ABCDEF",
        "Song",
        "Mapper",
        "ExpertPlus",
    ] {
        put_str(&mut b, s);
    }
    b.extend_from_slice(&123456i32.to_le_bytes());
    for s in ["Standard", "DefaultEnvironment", ""] {
        put_str(&mut b, s);
    }
    b.extend_from_slice(&18.0f32.to_le_bytes());
    b.push(0);
    for f in [1.8f32, 0.0, 0.0, 1.0] {
        b.extend_from_slice(&f.to_le_bytes());
    }
    b.push(SECTION_FRAMES);
    b.extend_from_slice(&3i32.to_le_bytes());
    for t in [0.0f32, 0.5, 0.5] {
        b.extend_from_slice(&t.to_le_bytes());
        b.extend_from_slice(&[0u8; FRAME_SIZE - 4]);
    }
    b.push(SECTION_NOTES);
    b.extend_from_slice(&2i32.to_le_bytes());
    for (ty, extra) in [(0i32, 72usize), (2, 0)] {
        b.extend_from_slice(&30500i32.to_le_bytes());
        b.extend_from_slice(&1.0f32.to_le_bytes());
        b.extend_from_slice(&0.5f32.to_le_bytes());
        b.extend_from_slice(&ty.to_le_bytes());
        b.extend(std::iter::repeat_n(0u8, extra));
    }
    b.push(SECTION_PAUSES);
    b.extend_from_slice(&1i32.to_le_bytes());
    b.extend_from_slice(&5i64.to_le_bytes());
    b.extend_from_slice(&2.0f32.to_le_bytes());
    b.push(SECTION_CUSTOM_DATA);
    b.extend_from_slice(&1i32.to_le_bytes());
    put_str(&mut b, "HeartBeatQuest");
    let mut hb = Vec::new();
    hb.extend_from_slice(&1i32.to_le_bytes());
    hb.extend_from_slice(&1i32.to_le_bytes());
    hb.extend_from_slice(&3.0f32.to_le_bytes());
    hb.extend_from_slice(&90i32.to_le_bytes());
    put_str(&mut hb, "band");
    b.extend_from_slice(&(hb.len() as i32).to_le_bytes());
    b.extend_from_slice(&hb);
    b
}

#[test]
fn whole_decode() {
    let r = decode(&sample()).unwrap();
    assert_eq!(r.info.player_name, "Néx");
    assert_eq!(r.info.platform, "steam");
    assert_eq!(r.info.score, 123456);
    assert_eq!(r.info.height, 1.8);
    assert_eq!(r.frames.len(), 1);
    assert_eq!((r.dropped_frames, r.repeated_frames.len()), (2, 1));
    assert_eq!(r.notes.len(), 2);
    assert!(r.notes[0].cut.is_some() && r.notes[1].cut.is_none());
    assert_eq!(
        r.pauses,
        vec![PauseEvent {
            duration: 5,
            time: 2.0
        }]
    );
    let hb = r.heart_beat().unwrap();
    assert_eq!((hb.frames[0].heartrate, hb.device.as_str()), (90, "band"));
}

#[test]
fn stream_matches_whole() {
    let bytes = sample();
    let whole = decode(&bytes).unwrap();
    for chunk in 1..=bytes.len() {
        let mut s = BsorStream::new();
        for c in bytes.chunks(chunk) {
            s.push(c).unwrap();
        }
        assert_eq!(s.finish().unwrap(), whole, "chunk {chunk}");
    }
}

#[test]
fn head_frames_tail() {
    let bytes = sample();
    let whole = decode(&bytes).unwrap();
    assert_eq!(decode_head(&bytes[..20]).unwrap(), None);
    let (info, layout) = decode_head(&bytes).unwrap().unwrap();
    assert_eq!(info, whole.info);
    let mut frames = Vec::new();
    let mut fr = FrameReader::new();
    for c in bytes[layout.frames_start()..layout.frames_end].chunks(7) {
        fr.push(c, &mut frames);
    }
    assert_eq!(frames, whole.frames);
    let tail = decode_tail(&bytes[layout.frames_end..]).unwrap();
    assert_eq!(tail.notes, whole.notes);
    assert_eq!(tail.custom_data, whole.custom_data);
}
