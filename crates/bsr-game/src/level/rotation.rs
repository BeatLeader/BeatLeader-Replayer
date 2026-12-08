use bsr_format::beatmap::Beatmap;

/// RotationTimeProcessor: the cumulative lane rotation STRICTLY before an object's beat
#[derive(Clone, Debug)]
pub struct RotationTable {
    pub(super) beats: Vec<f32>,
    pub(super) rotations: Vec<i32>,
}

impl RotationTable {
    pub fn new(beatmap: &Beatmap) -> RotationTable {
        Self::from_events(beatmap.rotation_events.clone())
    }

    pub fn from_events(mut events: Vec<bsr_format::beatmap::RotationEvent>) -> RotationTable {
        events.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        let mut rotation = 0i32;
        let mut first = 0;
        if let Some(e) = events.first() {
            if e.beat == 0.0 && e.rotation > 0.0 {
                rotation = e.rotation as i32;
                first = 1;
            }
        }
        let mut beats = vec![0.0];
        let mut rotations = vec![rotation];
        for e in &events[first.min(events.len())..] {
            rotation += e.rotation as i32;
            beats.push(e.beat);
            rotations.push(rotation);
        }
        RotationTable { beats, rotations }
    }

    /// ConvertBeatToRotation.
    pub fn at(&self, beat: f32) -> i32 {
        let n = self.beats.partition_point(|&b| b < beat);
        self.rotations[n.saturating_sub(1)]
    }
}

pub(super) fn object_rotation(own: Option<i32>, table: &RotationTable, beat: f32) -> i32 {
    own.unwrap_or_else(|| table.at(beat))
}
