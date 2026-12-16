use crate::objects::timeline::Timeline;

/// TimeManager.maximumDeltaTime (1.44.1); maximumParticleDeltaTime is 0.3 too: no split frames.
const MAXIMUM_DELTA_TIME: f32 = 0.3;

/// The effect timeline's frames as Time.deltaTime.
pub(super) fn grid_dts(timeline: &Timeline<'_>, time_scale: f32) -> Vec<f32> {
    let times = timeline.times;
    (0..times.len())
        .map(|k| {
            let recorded = timeline.dts.and_then(|d| d.get(k).copied());
            match recorded.filter(|d| d.is_finite()) {
                Some(dt) => dt,
                None if k > 0 => {
                    ((times[k] - times[k - 1]) / time_scale).clamp(0.0, MAXIMUM_DELTA_TIME)
                }
                None => 0.0,
            }
        })
        .collect()
}

/// The particle systems' frames: the timeline's, each followed by the run's repeated frames (the
/// song time held while Time.deltaTime ran on, as when the audio clock resumes after a freeze).
#[derive(Clone, Debug, Default)]
pub(super) struct Grid {
    pub(super) times: Vec<f32>,
    pub(super) dts: Vec<f32>,
    /// Each timeline frame's index in the grid.
    pub(super) of_frame: Vec<usize>,
}

impl Grid {
    /// `repeats`: (the timeline frame they follow, Time.deltaTime), ascending.
    pub(super) fn new(timeline: &Timeline<'_>, repeats: &[(usize, f32)], time_scale: f32) -> Grid {
        let dts = grid_dts(timeline, time_scale);
        let mut grid = Grid::default();
        let mut next = repeats.iter().peekable();
        for (k, (&t, &dt)) in timeline.times.iter().zip(&dts).enumerate() {
            grid.of_frame.push(grid.times.len());
            grid.times.push(t);
            grid.dts.push(dt);
            while let Some(&&(_, dt)) = next.peek().filter(|r| r.0 <= k) {
                grid.times.push(t);
                grid.dts.push(dt);
                next.next();
            }
        }
        grid
    }

    /// The grid frame delivering timeline frame `frame`: the replayer's Tick runs in the next one.
    fn delivery_frame(&self, frame: usize, after_update: bool) -> usize {
        match frame {
            _ if frame >= self.of_frame.len() => self.times.len(),
            0 => 0,
            _ if after_update => self.of_frame[frame],
            _ => self.of_frame[frame - 1] + 1,
        }
    }
}

/// (grid frame, after the frame's update) of an event the replayer delivers at `at`, its handler
/// seeing `seen`: a capture crossing hands it to the first frozen frame.
pub(super) fn emit_frame(
    timeline: &Timeline<'_>,
    grid: &Grid,
    at: f32,
    seen: f32,
) -> (usize, bool) {
    let frame = timeline.times.partition_point(|&t| t < at);
    let after = timeline.run_clock && at == seen && timeline.is_freeze_crossing(at);
    (grid.delivery_frame(frame, after), after)
}
