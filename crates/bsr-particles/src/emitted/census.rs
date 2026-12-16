use super::lanes::Lanes;
use super::{Emit, EmitRecord, EmittedSystem, SystemSettings, PERCENT_MAX};

const MIN_LIFETIME: f32 = 1e-5;

#[derive(Clone, Copy)]
struct Aging {
    percent: f32,
    inv_lifetime: f32,
    emit: u32,
}

#[derive(Clone, Default)]
pub(super) struct Census {
    pub(super) frames: usize,
    pub(super) emits: usize,
    initial: Option<Lanes>,
    shape: Option<Lanes>,
    alive: Vec<Aging>,
    alive_per_emit: Vec<u32>,
    scroll: f32,
    /// Per frame: the scroll its update used, NaN without an update.
    pub(super) scrolls: Vec<f32>,
    pub(super) scroll_after: Vec<f32>,
    pub(super) counts: Vec<u32>,
    pub(super) records: Vec<EmitRecord>,
}

pub(super) struct Start {
    pub(super) seed: u32,
    pub(super) lifetime: f32,
    pub(super) size: f32,
}

/// InitialModule::StartExternal: attribute by attribute, one draw per group of the requested count
/// (three for a 3D rotation), before the cap.
pub(super) fn start_draws(lanes: &mut Lanes, settings: &SystemSettings, emit: &Emit) -> Vec<Start> {
    let groups = emit.count.div_ceil(4) as usize;
    let rotation_draws = if settings.align_to_direction { 3 } else { 1 };
    lanes.skip(rotation_draws * groups);
    let [size_min, size_max] = settings.start_size;
    let sizes: Vec<f32> = (0..groups)
        .flat_map(|_| lanes.uniform())
        .map(|u| (size_max - size_min) * u + size_min)
        .collect();
    if emit.color.is_none() {
        lanes.skip(groups);
    }
    let seeds: Vec<u32> = (0..groups).flat_map(|_| lanes.next()).collect();
    let [min, max] = emit.lifetime.unwrap_or(settings.start_lifetime);
    (0..groups)
        .flat_map(|_| lanes.uniform())
        .zip(seeds)
        .zip(sizes)
        .map(|((u, seed), size)| Start {
            seed,
            lifetime: ((max - min) * u + min).max(MIN_LIFETIME),
            size,
        })
        .collect()
}

impl EmittedSystem {
    pub(super) fn advance_census(&mut self, through: usize) {
        let through = through.min(self.dts.len());
        let census = &mut self.census;
        let initial = census
            .initial
            .get_or_insert_with(|| Lanes::new(self.settings.seed));
        let mut initial = *initial;
        let mut shape = *census
            .shape
            .get_or_insert_with(|| Lanes::new(self.settings.seed));
        let scroll_speed = self.noise.as_ref().map_or(0.0, |(n, _)| n.scroll_speed);
        while census.frames < through {
            let k = census.frames;
            Self::census_emits(
                census,
                &self.emits,
                &self.settings,
                &mut initial,
                &mut shape,
                k,
                false,
            );
            let dt = self.dts[k];
            if census.alive.is_empty() || dt == 0.0 {
                census.scrolls.push(f32::NAN);
            } else {
                census.scroll += scroll_speed * dt;
                census.scrolls.push(census.scroll);
                let step = 100.0 * dt;
                let mut i = 0;
                while i < census.alive.len() {
                    let a = &mut census.alive[i];
                    a.percent = (a.percent + a.inv_lifetime * step).min(PERCENT_MAX);
                    if a.percent > 100.0 {
                        let e = a.emit as usize;
                        census.alive.swap_remove(i);
                        census.alive_per_emit[e] -= 1;
                        if census.alive_per_emit[e] == 0 {
                            census.records[e].last_frame = k.wrapping_sub(1);
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            census.scroll_after.push(census.scroll);
            Self::census_emits(
                census,
                &self.emits,
                &self.settings,
                &mut initial,
                &mut shape,
                k,
                true,
            );
            census.counts.push(census.alive.len() as u32);
            census.frames += 1;
        }
        census.initial = Some(initial);
        census.shape = Some(shape);
    }

    fn census_emits(
        census: &mut Census,
        emits: &[Emit],
        settings: &SystemSettings,
        initial: &mut Lanes,
        shape: &mut Lanes,
        frame: usize,
        after_update: bool,
    ) {
        while let Some(emit) = emits
            .get(census.emits)
            .filter(|e| e.frame == frame && e.after_update == after_update)
        {
            let record_initial = *initial;
            let record_shape = *shape;
            let count_before = census.alive.len() as u32;
            let starts = start_draws(initial, settings, emit);
            let accepted = if count_before >= settings.max_particles {
                0
            } else {
                emit.count.min(settings.max_particles - count_before)
            };
            shape.skip(accepted.div_ceil(4) as usize * settings.shape_draws_per_group());
            census
                .alive
                .extend(starts.iter().take(accepted as usize).map(|s| Aging {
                    percent: 0.0,
                    inv_lifetime: 1.0 / s.lifetime,
                    emit: census.emits as u32,
                }));
            census.alive_per_emit.push(accepted);
            census.records.push(EmitRecord {
                initial: record_initial,
                shape: record_shape,
                count_before,
                accepted,
                last_frame: if accepted > 0 { usize::MAX } else { 0 },
            });
            census.emits += 1;
        }
    }
}
