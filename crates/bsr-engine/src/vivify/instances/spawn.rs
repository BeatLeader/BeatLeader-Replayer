//! InstantiatePrefab activates a prefab in the frame that delivers its event, and its Animators and
//! ParticleSystems run that frame's Time.deltaTime at their own speed before the sync controllers'
//! first Update; from then on they follow the song, that far ahead (harness dumps:
//! ParticleSystem.time - song = the spawn frame's deltaTime x simulationSpeed).

use super::*;

/// Song times of a run's frames and their Time.deltaTime (NaN where unrecorded).
#[derive(Clone, Debug, Default)]
pub struct SpawnFrames {
    pub times: Vec<f32>,
    pub delta_times: Vec<f32>,
}

/// Unity's default Time.maximumDeltaTime.
const MAX_DELTA: f32 = 1.0 / 3.0;

fn usable(d: &f32) -> bool {
    d.is_finite() && *d > 0.0
}

fn typical(recorded: &[f32]) -> Option<f32> {
    let mut d: Vec<f32> = recorded.iter().copied().filter(usable).collect();
    d.sort_by(f32::total_cmp);
    d.get(d.len() / 2).copied()
}

/// Time.deltaTime of the first frame at or past `t`: recorded, else a typical recorded one, else
/// the song step into it (`time_scale` song seconds per second).
pub(in crate::vivify) fn spawn_delta(
    times: &[f32],
    recorded: &[f32],
    time_scale: f32,
    t: f32,
) -> Option<f32> {
    let k = times.partition_point(|&x| x < t);
    if k >= times.len() {
        return None;
    }
    let step = || {
        let step = match k {
            0 if times[0] > 0.0 => times[0],
            0 => times.get(1).map_or(0.0, |n| n - times[0]),
            _ => times[k] - times[k - 1],
        };
        Some(step / time_scale).filter(usable)
    };
    let dt = recorded
        .get(k)
        .copied()
        .filter(usable)
        .or_else(|| typical(recorded))
        .or_else(step)?;
    Some(dt.min(MAX_DELTA))
}

impl VivifyRenderer {
    /// The run's own frames (bsr-shot's game runs): else each spawn's lead comes from the replay's.
    pub fn set_spawn_frames(&mut self, frames: Option<SpawnFrames>) {
        self.spawn_frames = frames;
        let events = self.show.prefabs.len().min(self.instances.len());
        for inst in &mut self.instances[..events] {
            inst.lead = None;
        }
        self.update_spawn_leads(None);
        let mut leads: Vec<String> = self.instances[..events]
            .iter()
            .map(|i| i.lead.map_or("-".into(), |l| format!("{:.4}", l)))
            .collect();
        leads.dedup();
        self.log
            .push(format!("spawn leads (s): {}", leads.join(" ")));
    }

    pub(super) fn update_spawn_leads(&mut self, replay: Option<&bsr_game::replay::ReplayTrack>) {
        let events = self.show.prefabs.len().min(self.instances.len());
        for ei in 0..events {
            if self.instances[ei].lead.is_some() {
                continue;
            }
            let start = self.instances[ei].start;
            let lead = match (&self.spawn_frames, replay) {
                (Some(f), _) => spawn_delta(&f.times, &f.delta_times, 1.0, start),
                (None, Some(r)) => spawn_delta(&r.times, &[], r.time_scale, start),
                (None, None) => None,
            };
            if let Some(lead) = lead {
                self.instances[ei].lead = Some(lead);
                self.plan_event(ei);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::spawn_delta;

    #[test]
    fn recorded_then_typical_then_song_step() {
        let times = [0.0, 0.0409, 0.0464, 2.0, 2.0167];
        let nan = f32::NAN;
        // the 512ea run recorded its song-0 frame
        assert_eq!(
            spawn_delta(&times, &[0.0085, nan, nan, 0.0167, 0.0167], 1.0, 0.0),
            Some(0.0085)
        );
        // terrain1's records start at 2 s: a typical frame
        assert_eq!(
            spawn_delta(&times, &[nan, nan, nan, 0.0167, 0.0167], 1.0, 0.0),
            Some(0.0167)
        );
        // a replay: its first frame's song time, then the steps (in real seconds)
        let replay = [0.0244, 0.0475, 0.0689];
        assert_eq!(spawn_delta(&replay, &[], 1.0, 0.0), Some(0.0244));
        let d = spawn_delta(&replay, &[], 1.5, 0.03).unwrap();
        assert!((d - (0.0475 - 0.0244) / 1.5).abs() < 1e-6, "{d}");
        // not streamed yet; a hitch is clamped to maximumDeltaTime
        assert_eq!(spawn_delta(&replay, &[], 1.0, 5.0), None);
        assert_eq!(spawn_delta(&[0.0, 2.0], &[], 1.0, 1.0), Some(1.0 / 3.0));
    }
}
