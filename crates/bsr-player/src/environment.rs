use crate::hooks::random;
use crate::lights::{advance_lights, step_lights, LIGHT_SLICE_MS};
use crate::to_err;
use crate::{Error, Player};

/// The pcref harness's fixed IRandom sample.
pub(crate) const COMPARISON_RANDOM: f32 = 0.25;

pub(crate) const COMPARISON_PARTICLE_SEED: u32 = 0x2545_f491;

/// Random as the game's (Environment.TickCount, autoRandomSeed).
pub(crate) fn particle_seed(comparison: bool) -> u32 {
    if comparison {
        COMPARISON_PARTICLE_SEED
    } else {
        (random() * 4_294_967_296.0) as u32
    }
}

#[derive(Default)]
pub(crate) struct EnvStream {
    pub(crate) head: Vec<u8>,
    pub(crate) begun: bool,
    pub(crate) carry: Vec<u8>,
    pub(crate) carry_at: u64,
    pub(crate) written: bool,
    pub(crate) received: u64,
    pub(crate) total: Option<u64>,
}

impl Player {
    pub fn load_objects(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let stats = self
            .renderer
            .objects
            .load_assets(&self.gpu.device, &self.gpu.queue, bytes)
            .map_err(|e| Error::new(&e))?;
        if let Some(session) = &self.session {
            self.renderer.objects.set_level(session.game.level());
            if let Some(sections) = &self.incoming.sections {
                self.renderer
                    .objects
                    .set_cut_infos(session.game.level(), &sections.notes);
            }
        }
        Ok(format!("{stats:?}"))
    }

    pub fn env_stream_begin(&mut self) {
        self.env_stream = Some(EnvStream::default());
    }

    pub fn env_push(&mut self, chunk: &[u8]) -> Result<u32, Error> {
        let stream = self
            .env_stream
            .as_mut()
            .ok_or_else(|| Error::new("no pack streaming"))?;
        stream.received += chunk.len() as u64;
        let device = &self.gpu.device;
        let queue = &self.gpu.queue;
        let gpu_err = |e: String| Error::new(&e);
        if !stream.begun {
            stream.head.extend_from_slice(chunk);
            if stream.total.is_none() {
                stream.total = bsr_pack::pack_len(&stream.head).map_err(to_err)?;
            }
            let Some(pack) = bsr_pack::Pack::read_partial(&stream.head).map_err(to_err)? else {
                return Ok(0);
            };
            let at = bsr_pack::section_table(&stream.head)
                .map_err(to_err)?
                .and_then(|t| {
                    t.iter()
                        .find(|s| s.tag == bsr_pack::tag::TEXELS)
                        .map(|s| s.offset as usize)
                })
                .unwrap_or(0);
            self.renderer.particle_seed = particle_seed(self.comparison);
            self.renderer
                .begin_env_pack(device, queue, pack)
                .map_err(gpu_err)?;
            self.env_loaded = true;
            self.light_setup = None;
            self.env_epoch += 1;
            if let Some(staged) = &mut self.staged {
                staged.light_setup = None;
            }
            self.env_stats = None;
            stream.begun = true;
            let texels = stream.head.get(at..).unwrap_or(&[]);
            match self
                .renderer
                .env_texels(device, queue, texels, 0)
                .map_err(gpu_err)?
            {
                Some(next) => {
                    stream.carry = texels[(next as usize).min(texels.len())..].to_vec();
                    stream.carry_at = next;
                }
                None => stream.written = true,
            }
            stream.head = Vec::new();
        } else if !stream.written {
            stream.carry.extend_from_slice(chunk);
            match self
                .renderer
                .env_texels(device, queue, &stream.carry, stream.carry_at)
                .map_err(gpu_err)?
            {
                Some(next) => {
                    stream.carry.drain(..(next - stream.carry_at) as usize);
                    stream.carry_at = next;
                }
                None => {
                    stream.written = true;
                    stream.carry = Vec::new();
                }
            }
        }
        Ok(if stream.written { 2 } else { 1 })
    }

    pub fn env_stream_end(&mut self) -> Result<(), Error> {
        let stream = self
            .env_stream
            .take()
            .ok_or_else(|| Error::new("no pack streaming"))?;
        if !stream.written || stream.total != Some(stream.received) {
            return Err(Error::new(&format!(
                "environment pack truncated: {} of {:?} bytes",
                stream.received, stream.total
            )));
        }
        Ok(())
    }

    pub fn step_env(&mut self, max_pipelines: u32) -> Result<Option<String>, Error> {
        if self.env_stats.is_none() {
            let Some(stats) = self
                .renderer
                .step_env(
                    &self.gpu.device,
                    &self.gpu.queue,
                    max_pipelines.max(1) as usize,
                )
                .map_err(|e| Error::new(&e))?
            else {
                if let Some(session) = &self.session {
                    step_lights(
                        &self.renderer,
                        session,
                        &mut self.light_setup,
                        &mut self.load_steps,
                        LIGHT_SLICE_MS,
                        &self.colors,
                        self.quality,
                    )?;
                }
                return Ok(None);
            };
            self.env_stats = Some(format!("{stats:?}"));
        }
        if let Some(session) = &mut self.session {
            if !advance_lights(
                &mut self.renderer,
                &self.gpu,
                session,
                &mut self.light_setup,
                &mut self.load_steps,
                LIGHT_SLICE_MS,
                &self.colors,
                self.quality,
            )? {
                return Ok(None);
            }
        }
        Ok(self.env_stats.take())
    }

    pub fn load_env(&mut self, bytes: &[u8]) -> Result<String, Error> {
        self.renderer.particle_seed = particle_seed(self.comparison);
        let stats = self
            .renderer
            .load_env(&self.gpu.device, &self.gpu.queue, bytes)
            .map_err(|e| Error::new(&e))?;
        self.env_loaded = true;
        self.light_setup = None;
        self.env_epoch += 1;
        if let Some(staged) = &mut self.staged {
            staged.light_setup = None;
        }
        self.env_stats = None;
        if let Some(session) = &mut self.session {
            advance_lights(
                &mut self.renderer,
                &self.gpu,
                session,
                &mut self.light_setup,
                &mut self.load_steps,
                f64::INFINITY,
                &self.colors,
                self.quality,
            )?;
        }
        Ok(format!("{stats:?}"))
    }
}
