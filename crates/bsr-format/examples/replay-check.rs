use std::{env, fs};

fn main() {
    for path in env::args().skip(1) {
        let bytes = fs::read(&path).expect("read replay");
        let replay = bsr_format::bsor::decode(&bytes).expect("decode BSOR");
        assert!(!replay.frames.is_empty(), "replay has no motion");
        assert!(
            replay
                .frames
                .windows(2)
                .all(|pair| pair[0].time <= pair[1].time),
            "motion is out of order"
        );
        for frame in &replay.frames {
            assert!(frame.time.is_finite());
            for pose in [frame.head, frame.left, frame.right] {
                let p = pose.position;
                let q = pose.rotation;
                assert!([p.x, p.y, p.z, q.x, q.y, q.z, q.w]
                    .iter()
                    .all(|v| v.is_finite()));
            }
        }
        println!(
            "{path}: {} frames ({} dropped), {} notes, {} walls, {} heights; {} {} {}",
            replay.frames.len(),
            replay.dropped_frames,
            replay.notes.len(),
            replay.walls.len(),
            replay.heights.len(),
            replay.info.hash,
            replay.info.mode,
            replay.info.difficulty
        );
    }
}
