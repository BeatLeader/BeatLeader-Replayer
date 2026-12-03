//! An extension module drawing through the viewer (crates/bsr-ext): the GPU resources it made, the work it queued for
//! the next frame, its scene draws.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU32, Ordering};

use bsr_ext as ext;
use ext::{Command, Kind, Target};

mod compile;
use compile::{Built, Compiler, Key};

/// ExtRenderers made: each one's pipeline labels carry its number (the page's compiles are matched by label).
static RENDERERS: AtomicU32 = AtomicU32::new(0);

/// The module's end of the calls: a library loaded natively, the page's wasm module through JS.
pub trait ExtBridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String>;
    /// The answer left where the call put it (the page's: in JS memory), read in pieces; None: `call`'s bytes.
    fn call_in_place(&mut self, _message: &[u8]) -> Option<Result<Box<dyn AnswerBytes>, String>> {
        None
    }
}

/// An answer outside this memory: its length and a copy of a span of it.
pub trait AnswerBytes {
    fn len(&self) -> usize;
    /// `out.len()` bytes from `at`.
    fn read(&self, at: usize, out: &mut [u8]);
    /// `write` in one write from where the answer is; None: the data has to be copied out.
    fn write_texture(&self, _queue: &wgpu::Queue, _texture: &wgpu::Texture, _write: &TextureWrite) -> Option<Result<(), String>> {
        None
    }
}

/// A WriteTexture command's fields, its data the answer's `len` bytes from `at`.
pub struct TextureWrite {
    pub mip: u32,
    pub origin: [u32; 3],
    pub size: [u32; 3],
    pub bytes_per_row: u32,
    pub at: usize,
    pub len: usize,
}

// bsr-ext's command tags of the writes (Command::tag)
const WRITE_BUFFER: u16 = 12;
const WRITE_TEXTURE: u16 = 13;
/// An answer above this is read in pieces, a buffer write above it in chunks of this many bytes, a texture write above
/// it straight from the answer: a load's answer never becomes one block of this memory, which a wasm page keeps at its
/// high-water mark (a load of a hundred-odd megabytes grew the page by twice that).
const IN_PLACE_CHUNK: usize = 4 << 20;
/// The other commands are read this many bytes at a time (a JS call each on the page).
const IN_PLACE_WINDOW: usize = 1 << 20;

/// A module built as a native library: the page's wasm ABI (`bsr_ext_alloc`, `bsr_ext_call`, `bsr_ext_free`).
#[cfg(not(target_arch = "wasm32"))]
pub struct LibraryBridge {
    alloc: unsafe extern "C" fn(usize) -> *mut u8,
    call: unsafe extern "C" fn(*const u8, usize) -> *mut u8,
    free: unsafe extern "C" fn(*mut u8, usize),
    _library: libloading::Library,
}

#[cfg(not(target_arch = "wasm32"))]
impl LibraryBridge {
    pub fn open(path: &std::path::Path) -> Result<LibraryBridge, String> {
        // SAFETY: loading runs the library's initializers, and its exports are taken with the ABI's signatures
        unsafe {
            let library = libloading::Library::new(path).map_err(|e| e.to_string())?;
            let alloc = *library.get::<unsafe extern "C" fn(usize) -> *mut u8>(b"bsr_ext_alloc").map_err(|e| e.to_string())?;
            let call = *library.get::<unsafe extern "C" fn(*const u8, usize) -> *mut u8>(b"bsr_ext_call").map_err(|e| e.to_string())?;
            let free = *library.get::<unsafe extern "C" fn(*mut u8, usize)>(b"bsr_ext_free").map_err(|e| e.to_string())?;
            Ok(LibraryBridge { alloc, call, free, _library: library })
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ExtBridge for LibraryBridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        // SAFETY: the buffers are the module's own, used within the lengths the ABI gives them
        unsafe {
            let buf = (self.alloc)(message.len());
            if buf.is_null() {
                return Err("the module couldn't allocate the message".into());
            }
            std::ptr::copy_nonoverlapping(message.as_ptr(), buf, message.len());
            let answer = (self.call)(buf, message.len());
            (self.free)(buf, message.len());
            if answer.is_null() {
                return Err("the module failed".into());
            }
            let len = u32::from_le_bytes(std::slice::from_raw_parts(answer, 4).try_into().unwrap()) as usize;
            let out = std::slice::from_raw_parts(answer.add(4), len).to_vec();
            (self.free)(answer, 4 + len);
            Ok(out)
        }
    }
}

enum Work {
    Dispatch { pipeline: u32, groups: Vec<u32>, count: [u32; 3] },
    Offscreen { color: u32, clear: Option<[f32; 4]>, draws: Vec<ext::Draw> },
    Copy { src: u32, src_offset: u64, dst: u32, dst_offset: u64, size: u64 },
}

struct Pipeline {
    main: wgpu::RenderPipeline,
    /// The reflection's: front faces flipped (GL.invertCulling). Scene pipelines only.
    mirror: Option<wgpu::RenderPipeline>,
    /// A screen pass composite's (Target::Screen).
    screen: bool,
    /// The module's bind groups a draw must give.
    groups: usize,
}

/// The viewer's group 0 of a draw.
#[derive(Clone, Copy)]
enum Host<'p> {
    Offscreen,
    Scene(ext::ViewKind, &'p wgpu::BindGroup),
    Screen(&'p wgpu::BindGroup),
}

pub struct ExtRenderer {
    bridge: Box<dyn ExtBridge>,
    pub name: String,
    pub version: Option<u32>,
    /// Why the module stopped (a failed call, a bad answer): nothing more is sent or drawn.
    pub failed: Option<String>,
    frame_layout: wgpu::BindGroupLayout,
    /// Group 0 of the screen pipelines (bsr_ext::SCREEN_WGSL).
    screen_layout: wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    shaders: HashMap<u32, wgpu::ShaderModule>,
    layouts: HashMap<u32, wgpu::BindGroupLayout>,
    /// Each render pipeline's command, to make it again at another sample count.
    pipeline_commands: HashMap<u32, Vec<u8>>,
    pipelines: HashMap<u32, Pipeline>,
    computes: HashMap<u32, wgpu::ComputePipeline>,
    /// Every compute pipeline asked for (built, building or failed).
    compute_ids: std::collections::HashSet<u32>,
    buffers: HashMap<u32, wgpu::Buffer>,
    textures: HashMap<u32, wgpu::Texture>,
    views: HashMap<u32, wgpu::TextureView>,
    samplers: HashMap<u32, wgpu::Sampler>,
    groups: HashMap<u32, wgpu::BindGroup>,
    /// The work not run yet, in order, each with the call that queued it: held while it touches something made at or
    /// after the oldest pipeline still building.
    work: Vec<(Work, u64)>,
    /// Stable-sorted by queue.
    draws: Vec<ext::Draw>,
    /// The frame's screen pass: its draws and its composite.
    screen: Option<(Vec<ext::Draw>, Vec<ext::Draw>)>,
    /// The viewer's own parts the module's groups stand in for ([`Self::hide`]).
    hide: ext::HideVanilla,
    /// The render and compute pipelines being built off the frame thread.
    compiler: Compiler,
    /// The pipelines building: their creation sequence and the call that asked for them.
    building: HashMap<Key, (u64, u64)>,
    /// The calls made (the Hello the first).
    calls: u64,
    /// Each live resource's creation sequence, one count over every kind.
    seqs: HashMap<(Kind, u32), u64>,
    next_seq: u64,
    /// This renderer's number in its pipelines' labels.
    tag: u32,
    /// Pipelines built at once on the frame thread (bsr-shot: a capture's frames as the module's answers make them).
    pub sync_pipelines: bool,
    /// The last finished wave of background builds: how many, ms until the last one.
    pub last_build: Option<(usize, f64)>,
    /// The latest errors, newest last.
    pub errors: Vec<String>,
    /// A frame at the previous frame's song time is a game frame with the time stopped (bsr-shot: a capture's freeze),
    /// so the later frames' history holds its pose. Off on the page, where a pause redraws one game frame.
    pub frozen_frames: bool,
    /// The next frame's dt in place of its song step (bsr-shot: a capture's crossing frame, whose deltaTime is the
    /// whole frame while the harness trims its song step).
    pub next_dt: Option<f32>,
    /// The next frame's clock (the game's Time.time) in place of its song time (bsr-shot: from a pcref run's frame
    /// times).
    pub next_clock: Option<f64>,
    /// Each frame takes the previous frame's hands, head and history, with its own step, clock and views (bsr-shot: a
    /// replay in the game). BeatLeader's replayer poses the sabers in its Tick (Zenject's SceneKernel.Update, order
    /// -9997) at AudioTimeSyncController.songTime, which only moves later in the frame (-5000), so every game frame of a
    /// replay shows the previous frame's poses. Off on the page: live play has no such lag.
    pub pose_lag: bool,
    /// The previous frame's song time (None after a new replay), the frames sent, the frames since the song time last
    /// moved.
    last: Option<f32>,
    frames: u64,
    repeats: usize,
    /// With `pose_lag`: the last frame's own poses, and the poses it was given in their place.
    lag_prev: Option<LaggedPoses>,
    lag_used: Option<LaggedPoses>,
}

type LaggedPoses = ([ext::Hand; 2], ext::Pose, Vec<[ext::Pose; 2]>);

const MAX_ERRORS: usize = 32;
/// The longest step between frames that isn't a jump (s of song time).
const MAX_STEP: f32 = 0.5;

impl ExtRenderer {
    /// Greets the module; an error when it doesn't answer with this protocol's version.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, bridge: Box<dyn ExtBridge>, frame_layout: wgpu::BindGroupLayout, color_format: wgpu::TextureFormat, depth_format: wgpu::TextureFormat, samples: u32) -> Result<ExtRenderer, String> {
        let texture = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None };
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ext screen"),
            entries: &[texture(0), texture(1), wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }],
        });
        let mut r = ExtRenderer {
            bridge,
            name: String::new(),
            version: None,
            failed: None,
            frame_layout,
            screen_layout,
            color_format,
            depth_format,
            samples,
            shaders: HashMap::new(),
            layouts: HashMap::new(),
            pipeline_commands: HashMap::new(),
            pipelines: HashMap::new(),
            computes: HashMap::new(),
            compute_ids: Default::default(),
            buffers: HashMap::new(),
            textures: HashMap::new(),
            views: HashMap::new(),
            samplers: HashMap::new(),
            groups: HashMap::new(),
            work: Vec::new(),
            draws: Vec::new(),
            screen: None,
            hide: ext::HideVanilla::default(),
            compiler: Compiler::new(device),
            building: HashMap::new(),
            calls: 0,
            seqs: HashMap::new(),
            next_seq: 0,
            tag: RENDERERS.fetch_add(1, Ordering::Relaxed),
            sync_pipelines: false,
            last_build: None,
            errors: Vec::new(),
            frozen_frames: false,
            next_dt: None,
            next_clock: None,
            pose_lag: false,
            last: None,
            frames: 0,
            repeats: 0,
            lag_prev: None,
            lag_used: None,
        };
        r.send(device, queue, &ext::Message::Hello { version: ext::VERSION });
        if let Some(e) = r.failed.take() {
            return Err(e);
        }
        match r.version {
            Some(ext::VERSION) => Ok(r),
            Some(v) => Err(format!("module {:?} speaks protocol {v}, the viewer {}", r.name, ext::VERSION)),
            None => Err("the module didn't answer with its version".into()),
        }
    }

    pub fn active(&self) -> bool {
        self.failed.is_none()
    }

    /// No pipeline is building (held shots and benches wait for it).
    pub fn ready(&self) -> bool {
        self.compiler.pending() == 0
    }

    /// The pipelines still building.
    pub fn pipelines_pending(&self) -> usize {
        self.compiler.pending()
    }

    /// The viewer's own parts the module's groups stand in for (the module's choice, readiness included).
    pub fn hide(&self) -> ext::HideVanilla {
        self.hide
    }

    /// Takes the pipelines built since the last call.
    fn collect_pipelines(&mut self, device: &wgpu::Device) {
        for (key, result) in self.compiler.poll(device) {
            self.building.remove(&key);
            match (key, result) {
                (Key::Render(id), Ok(Built::Render(p))) => {
                    self.pipelines.insert(id, p);
                }
                (Key::Compute(id), Ok(Built::Compute(p))) => {
                    self.computes.insert(id, p);
                }
                (_, Ok(_)) => {}
                (_, Err(e)) => self.error(e),
            }
        }
        if let Some((n, ms)) = self.compiler.wave_done() {
            log::info!("extension {}: {n} pipelines built in {ms:.0} ms", self.name);
            self.last_build = Some((n, ms));
        }
    }

    /// FrameInput::ready_through.
    fn ready_through(&self) -> u64 {
        calls_ready(self.calls, self.building.values().map(|&(_, call)| call).chain(self.work.iter().map(|&(_, call)| call)))
    }

    /// The creation sequence of the oldest pipeline still building.
    fn oldest_building(&self) -> Option<u64> {
        self.building.values().map(|&(seq, _)| seq).min()
    }

    fn made(&mut self, kind: Kind, id: u32) {
        self.seqs.insert((kind, id), self.next_seq);
        self.next_seq += 1;
    }

    /// Resource `id` of `kind` was made at or after sequence `from` (one no longer live: no).
    fn young(&self, kind: Kind, id: u32, from: u64) -> bool {
        self.seqs.get(&(kind, id)).is_some_and(|&s| s >= from)
    }

    fn draw_young(&self, d: &ext::Draw, from: u64) -> bool {
        self.young(Kind::RenderPipeline, d.pipeline, from)
            || d.groups.iter().any(|&g| self.young(Kind::BindGroup, g, from))
            || d.vertex.iter().any(|v| self.young(Kind::Buffer, v.buffer, from))
            || d.index.is_some_and(|ix| self.young(Kind::Buffer, ix.buffer, from))
    }

    /// `w` touches something made at or after sequence `from`.
    fn work_young(&self, w: &Work, from: u64) -> bool {
        match w {
            Work::Dispatch { pipeline, groups, .. } => self.young(Kind::ComputePipeline, *pipeline, from) || groups.iter().any(|&g| self.young(Kind::BindGroup, g, from)),
            Work::Copy { src, dst, .. } => self.young(Kind::Buffer, *src, from) || self.young(Kind::Buffer, *dst, from),
            Work::Offscreen { color, draws, .. } => self.young(Kind::View, *color, from) || draws.iter().any(|d| self.draw_young(d, from)),
        }
    }

    /// The frames sent so far.
    pub fn frames_sent(&self) -> u64 {
        self.frames
    }

    /// One message to the module, its answer carried out. A frame's answer replaces the scene draws.
    pub fn send(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, message: &ext::Message<'_>) {
        if self.failed.is_some() {
            return;
        }
        enum Answer {
            Bytes(Vec<u8>),
            InPlace(Box<dyn AnswerBytes>),
        }
        self.calls += 1;
        let encoded = message.encode();
        let answer = match self.bridge.call_in_place(&encoded) {
            Some(Ok(a)) if a.len() > IN_PLACE_CHUNK => Answer::InPlace(a),
            Some(Ok(a)) => {
                let mut bytes = vec![0; a.len()];
                a.read(0, &mut bytes);
                Answer::Bytes(bytes)
            }
            Some(Err(e)) => return self.fail(e),
            None => match self.bridge.call(&encoded) {
                Ok(a) => Answer::Bytes(a),
                Err(e) => return self.fail(e),
            },
        };
        match message {
            ext::Message::Frame(_) => {
                self.draws.clear();
                self.screen = None;
            }
            ext::Message::Replay(_) => self.last = None,
            _ => {}
        }
        match answer {
            Answer::Bytes(bytes) => self.apply(device, queue, &bytes),
            Answer::InPlace(big) => self.apply_in_place(device, queue, &*big),
        }
    }

    /// A frame: its index, step and seek flag (a jump back or of more than MAX_STEP) from the previous frame's song time,
    /// and the note events (`events`: the replay's, by delivery) BeatLeader's replayer raises in it: those delivered in
    /// (previous frame, this frame], one whose delivery is a freeze's crossing frame in the first frozen frame after it
    /// (with `frozen_frames`). A frame at the previous frame's song time is a redraw, or with `frozen_frames` a game frame
    /// whose history starts with this pose once per earlier frame at this song time.
    pub fn frame(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mut input: ext::FrameInput, events: &[ExtEvent]) {
        self.collect_pipelines(device);
        // built at once (bsr-shot): this frame's answer too, so its groups draw in it, as before the background builds
        input.ready_through = if self.sync_pipelines { u64::MAX } else { self.ready_through() };
        let dt = self.last.map_or(0.0, |l| input.song_time - l);
        input.seek = self.last.is_none() || !(0.0..=MAX_STEP).contains(&dt);
        let next_dt = self.next_dt.take();
        input.dt = if input.seek { 0.0 } else { next_dt.unwrap_or(dt) };
        self.repeats = if !input.seek && dt == 0.0 { self.repeats + 1 } else { 0 };
        if let (false, Some(last)) = (input.seek, self.last) {
            let now = input.song_time;
            let held = |e: &ExtEvent| self.frozen_frames && e.after_crossing && e.at == now;
            let from = events.partition_point(|e| e.at <= last);
            let to = events.partition_point(|e| e.at <= now);
            input.events.extend(events[from..to.max(from)].iter().filter(|e| !held(e)).map(|e| e.event));
            if self.frozen_frames && self.repeats == 1 {
                let at = events.partition_point(|e| e.at < now);
                input.events.extend(events[at..to.max(at)].iter().filter(|e| held(e)).map(|e| e.event));
            }
        }
        input.redraw = !self.frozen_frames && self.repeats > 0;
        if self.frozen_frames && self.repeats > 0 {
            let pose = [input.hands[0].pose, input.hands[1].pose];
            input.history.splice(0..0, std::iter::repeat_n(pose, self.repeats.min(ext::HISTORY_FRAMES)));
            input.history.truncate(ext::HISTORY_FRAMES);
        }
        if self.pose_lag {
            let lagged = if input.redraw {
                self.lag_used.clone()
            } else {
                let lagged = if input.seek { None } else { self.lag_prev.take() };
                self.lag_prev = Some((input.hands, input.head, input.history.clone()));
                self.lag_used = lagged.clone();
                lagged
            };
            if let Some((hands, head, history)) = lagged {
                (input.hands, input.head, input.history) = (hands, head, history);
            }
        }
        input.clock = self.next_clock.take().unwrap_or(input.song_time as f64);
        self.last = Some(input.song_time);
        self.frames += 1;
        input.index = self.frames;
        self.send(device, queue, &ext::Message::Frame(input));
    }

    /// A frame that won't be drawn (bsr-shot's frames before a shot): as `frame`, its work submitted at once, after its
    /// uploads and before the next frame's (a module's simulation state carries from frame to frame).
    pub fn advance(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, input: ext::FrameInput, events: &[ExtEvent]) {
        self.frame(device, queue, input, events);
        if self.work.is_empty() {
            return;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ext advance") });
        self.encode_work(&mut encoder);
        queue.submit([encoder.finish()]);
    }

    fn fail(&mut self, e: String) {
        log::error!("extension {}: {e}", self.name);
        self.failed = Some(e);
        self.draws.clear();
        self.screen = None;
        self.work.clear();
        self.hide = ext::HideVanilla::default();
    }

    fn error(&mut self, e: String) {
        log::warn!("extension {}: {e}", self.name);
        if self.errors.len() >= MAX_ERRORS {
            self.errors.remove(0);
        }
        self.errors.push(e);
    }

    fn apply(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, answer: &[u8]) {
        let commands = match ext::decode_commands(answer) {
            Ok(c) => c,
            Err(e) => return self.fail(format!("bad answer: {e}")),
        };
        for c in commands {
            if let Err(e) = self.run(device, queue, c) {
                self.error(e);
            }
        }
        self.draws.sort_by_key(|d| d.queue);
    }

    /// `apply` for an answer read in pieces: the commands copied out a window of IN_PLACE_WINDOW bytes at a time and
    /// run, a write above IN_PLACE_CHUNK by write_in_place. A command that doesn't decode, or runs past the
    /// answer's end, stops the module after the commands before it ran.
    fn apply_in_place(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, answer: &dyn AnswerBytes) {
        let len = answer.len();
        // window[k] is the answer's byte window_at + k
        let mut window: Vec<u8> = Vec::new();
        let mut window_at = 0;
        let mut own: Vec<u8> = Vec::new();
        let mut at = 0;
        while at < len {
            if len - at < 6 {
                return self.fail("bad answer: a command header past its end".into());
            }
            if at < window_at || at + 6 > window_at + window.len() {
                fill_window(answer, &mut window, &mut window_at, at);
            }
            let head = &window[at - window_at..at - window_at + 6];
            let tag = u16::from_le_bytes([head[0], head[1]]);
            let n = u32::from_le_bytes([head[2], head[3], head[4], head[5]]) as usize;
            if n > len - at - 6 {
                return self.fail("bad answer: a command past its end".into());
            }
            if (tag == WRITE_BUFFER || tag == WRITE_TEXTURE) && n > IN_PLACE_CHUNK {
                if let Err(e) = self.write_in_place(device, queue, answer, tag, at + 6, n) {
                    self.error(e);
                }
                at += 6 + n;
                continue;
            }
            let bytes: &[u8] = if 6 + n > IN_PLACE_WINDOW {
                own.clear();
                own.resize(6 + n, 0);
                answer.read(at, &mut own);
                &own
            } else {
                if at + 6 + n > window_at + window.len() {
                    fill_window(answer, &mut window, &mut window_at, at);
                }
                &window[at - window_at..at - window_at + 6 + n]
            };
            let command = match ext::decode_commands(bytes) {
                Ok(mut c) if c.len() == 1 => c.pop().unwrap(),
                Ok(_) => return self.fail("bad answer: a command's length".into()),
                Err(e) => return self.fail(format!("bad answer: {e}")),
            };
            if let Err(e) = self.run(device, queue, command) {
                self.error(e);
            }
            at += 6 + n;
        }
        self.draws.sort_by_key(|d| d.queue);
    }

    /// A WriteBuffer or WriteTexture command's payload (`n` bytes from `at`) carried out without copying it whole: a
    /// buffer's in chunks of IN_PLACE_CHUNK bytes, a texture's straight from the answer (AnswerBytes::write_texture).
    /// The checks and errors are `run`'s.
    fn write_in_place(&self, device: &wgpu::Device, queue: &wgpu::Queue, answer: &dyn AnswerBytes, tag: u16, at: usize, n: usize) -> Result<(), String> {
        // the header: a buffer's 16 bytes, a texture's 40
        let header = if tag == WRITE_BUFFER { 16 } else { 40 };
        if n < header {
            return Err("bad write: its header".into());
        }
        let mut head = [0u8; 40];
        answer.read(at, &mut head[..header]);
        let word = |k: usize| u32::from_le_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]);
        if tag == WRITE_BUFFER {
            // id u32, offset u64, data (u32 length, bytes)
            let id = word(0);
            let offset = word(4) as u64 | (word(8) as u64) << 32;
            let len = word(12) as usize;
            if len > n - 16 {
                return Err(format!("bad write: buffer {id}'s data past its end"));
            }
            let b = self.buffers.get(&id).ok_or_else(|| format!("write: no buffer {id}"))?;
            // WebGPU's writeBuffer takes 4-byte multiples at 4-byte offsets
            if offset % 4 != 0 || offset + (len as u64).next_multiple_of(4) > b.size() {
                return Err(format!("write: buffer {id} at {offset} + {len} of {}", b.size()));
            }
            let mut chunk = vec![0u8; IN_PLACE_CHUNK.min(len.next_multiple_of(4))];
            let mut k = 0;
            while k < len {
                let m = IN_PLACE_CHUNK.min(len - k);
                let padded = m.next_multiple_of(4);
                answer.read(at + 16 + k, &mut chunk[..m]);
                chunk[m..padded].fill(0);
                queue.write_buffer(b, offset + k as u64, &chunk[..padded]);
                k += m;
            }
            return Ok(());
        }
        // id u32, mip u32, origin [u32; 3], size [u32; 3], bytes_per_row u32, data (u32 length, bytes)
        let (id, mip) = (word(0), word(4));
        let origin = [word(8), word(12), word(16)];
        let size = [word(20), word(24), word(28)];
        let bytes_per_row = word(32);
        let len = word(36) as usize;
        if len > n - 40 {
            return Err(format!("bad write: texture {id}'s data past its end"));
        }
        let t = self.textures.get(&id).ok_or_else(|| format!("write: no texture {id}"))?;
        // One write, never in rows: a write of part of a fresh texture layer makes WebGPU clear the whole layer first
        // (Dawn's lazy initialization), several times slower for a load's textures.
        let write = TextureWrite { mip, origin, size, bytes_per_row, at: at + 40, len };
        let (done, e) = crate::vivify::scoped(device, || answer.write_texture(queue, t, &write));
        if let Some(done) = done {
            done.map_err(|e| format!("write texture {id}: {e}"))?;
            return checked(e, || format!("write texture {id}"));
        }
        let mut data = vec![0u8; write.len];
        answer.read(write.at, &mut data);
        let (_, e) = crate::vivify::scoped(device, || {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: t, mip_level: mip, origin: wgpu::Origin3d { x: origin[0], y: origin[1], z: origin[2] }, aspect: wgpu::TextureAspect::All },
                &data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(size[1]) },
                wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: size[2].max(1) },
            )
        });
        checked(e, || format!("write texture {id}"))
    }

    fn run(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, c: Command<'_>) -> Result<(), String> {
        let made = match &c {
            Command::Shader { id, .. } => Some((Kind::Shader, *id)),
            Command::Layout { id, .. } => Some((Kind::Layout, *id)),
            Command::RenderPipeline(d) => Some((Kind::RenderPipeline, d.id)),
            Command::ComputePipeline { id, .. } => Some((Kind::ComputePipeline, *id)),
            Command::Buffer { id, .. } => Some((Kind::Buffer, *id)),
            Command::Texture { id, .. } => Some((Kind::Texture, *id)),
            Command::View { id, .. } => Some((Kind::View, *id)),
            Command::Sampler { id, .. } => Some((Kind::Sampler, *id)),
            Command::BindGroup { id, .. } => Some((Kind::BindGroup, *id)),
            _ => None,
        };
        if let Some((kind, id)) = made {
            self.made(kind, id);
        }
        match c {
            Command::Version { version, name } => {
                self.version = Some(version);
                self.name = name.to_string();
            }
            Command::Log { level, text } => match level {
                ext::LogLevel::Error => log::error!("extension {}: {text}", self.name),
                ext::LogLevel::Warn => log::warn!("extension {}: {text}", self.name),
                ext::LogLevel::Info => log::info!("extension {}: {text}", self.name),
                ext::LogLevel::Debug => log::debug!("extension {}: {text}", self.name),
            },
            Command::Shader { id, source } => {
                let (m, e) = crate::vivify::scoped(device, || device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(&format!("ext shader {id}")), source: wgpu::ShaderSource::Wgsl(source.into()) }));
                self.shaders.insert(id, m);
                checked(e, || format!("shader {id}"))?;
            }
            Command::Layout { id, entries } => {
                let entries: Vec<wgpu::BindGroupLayoutEntry> = entries.iter().map(layout_entry).collect();
                let (l, e) = crate::vivify::scoped(device, || device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(&format!("ext layout {id}")), entries: &entries }));
                self.layouts.insert(id, l);
                checked(e, || format!("layout {id}"))?;
            }
            Command::RenderPipeline(desc) => {
                let mut bytes = Vec::new();
                Command::RenderPipeline(desc.clone()).put(&mut bytes);
                self.pipeline_commands.insert(desc.id, bytes);
                self.pipelines.remove(&desc.id);
                self.build_render(device, desc.id)?;
            }
            Command::ComputePipeline { id, shader, entry, layouts } => {
                let module = self.shaders.get(&shader).ok_or_else(|| format!("compute pipeline {id}: no shader {shader}"))?.clone();
                let layouts = layouts.iter().map(|l| self.layouts.get(l).cloned().ok_or_else(|| format!("compute pipeline {id}: no layout {l}"))).collect::<Result<Vec<_>, _>>()?;
                let (label, entry) = (format!("ext{} compute {id}", self.tag), entry.to_string());
                let labels = vec![format!("compute:{label}")];
                let make: compile::Make = Box::new(move |device| {
                    let layouts: Vec<Option<&wgpu::BindGroupLayout>> = layouts.iter().map(Some).collect();
                    let (p, e) = crate::vivify::scoped(device, || {
                        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(&label), bind_group_layouts: &layouts, ..Default::default() });
                        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(&label), layout: Some(&layout), module: &module, entry_point: Some(&entry), compilation_options: Default::default(), cache: None })
                    });
                    checked(e, || format!("compute pipeline {id}"))?;
                    Ok(Built::Compute(p))
                });
                self.computes.remove(&id);
                self.compute_ids.insert(id);
                self.building.remove(&Key::Compute(id));
                match self.compiler.build(device, Key::Compute(id), labels, make, self.sync_pipelines) {
                    Some(built) => {
                        if let Built::Compute(p) = built? {
                            self.computes.insert(id, p);
                        }
                    }
                    None => self.building_since(Key::Compute(id), Kind::ComputePipeline, id),
                }
            }
            Command::Buffer { id, size, usage } => {
                let (b, e) = crate::vivify::scoped(device, || device.create_buffer(&wgpu::BufferDescriptor { label: Some(&format!("ext buffer {id}")), size: size.max(4).next_multiple_of(4), usage: buffer_usage(usage), mapped_at_creation: false }));
                self.buffers.insert(id, b);
                checked(e, || format!("buffer {id}"))?;
            }
            Command::Texture { id, desc } => {
                let (dimension, layers) = match desc.dim {
                    ext::TextureDim::D3 => (wgpu::TextureDimension::D3, desc.layers.max(1)),
                    _ => (wgpu::TextureDimension::D2, desc.layers.max(1)),
                };
                let (t, e) = crate::vivify::scoped(device, || {
                    device.create_texture(&wgpu::TextureDescriptor {
                        label: Some(&format!("ext texture {id}")),
                        size: wgpu::Extent3d { width: desc.width.max(1), height: desc.height.max(1), depth_or_array_layers: layers },
                        mip_level_count: desc.mips.max(1),
                        sample_count: 1,
                        dimension,
                        format: texture_format(desc.format),
                        usage: texture_usage(desc.usage),
                        view_formats: &[],
                    })
                });
                self.textures.insert(id, t);
                checked(e, || format!("texture {id}"))?;
            }
            Command::View { id, desc } => {
                let t = self.textures.get(&desc.texture).ok_or_else(|| format!("view {id}: no texture {}", desc.texture))?;
                let v = t.create_view(&wgpu::TextureViewDescriptor {
                    label: Some(&format!("ext view {id}")),
                    dimension: Some(view_dimension(desc.dim)),
                    base_mip_level: desc.base_mip,
                    mip_level_count: (desc.mips > 0).then_some(desc.mips),
                    base_array_layer: desc.base_layer,
                    array_layer_count: (desc.layers > 0).then_some(desc.layers),
                    ..Default::default()
                });
                self.views.insert(id, v);
            }
            Command::Sampler { id, desc } => {
                let s = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some(&format!("ext sampler {id}")),
                    address_mode_u: address_mode(desc.address[0]),
                    address_mode_v: address_mode(desc.address[1]),
                    address_mode_w: address_mode(desc.address[2]),
                    mag_filter: filter_mode(desc.mag),
                    min_filter: filter_mode(desc.min),
                    mipmap_filter: mipmap_filter_mode(desc.mip),
                    lod_min_clamp: desc.lod_min,
                    lod_max_clamp: desc.lod_max,
                    compare: desc.compare.map(compare),
                    anisotropy_clamp: desc.anisotropy.max(1),
                    border_color: None,
                });
                self.samplers.insert(id, s);
            }
            Command::BindGroup { id, layout, entries } => {
                let l = self.layouts.get(&layout).ok_or_else(|| format!("bind group {id}: no layout {layout}"))?;
                let mut resources = Vec::with_capacity(entries.len());
                for en in &entries {
                    let resource = match en.resource {
                        ext::Resource::Buffer { id: b, offset, size } => {
                            let buffer = self.buffers.get(&b).ok_or_else(|| format!("bind group {id}: no buffer {b}"))?;
                            wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset, size: wgpu::BufferSize::new(size) })
                        }
                        ext::Resource::View(v) => wgpu::BindingResource::TextureView(self.views.get(&v).ok_or_else(|| format!("bind group {id}: no view {v}"))?),
                        ext::Resource::Sampler(s) => wgpu::BindingResource::Sampler(self.samplers.get(&s).ok_or_else(|| format!("bind group {id}: no sampler {s}"))?),
                    };
                    resources.push(wgpu::BindGroupEntry { binding: en.binding, resource });
                }
                let (g, e) = crate::vivify::scoped(device, || device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(&format!("ext group {id}")), layout: l, entries: &resources }));
                self.groups.insert(id, g);
                checked(e, || format!("bind group {id}"))?;
            }
            Command::Free { kind, id } => {
                let found = match kind {
                    Kind::Shader => self.shaders.remove(&id).is_some(),
                    Kind::Layout => self.layouts.remove(&id).is_some(),
                    Kind::RenderPipeline => {
                        self.compiler.cancel(Key::Render(id));
                        self.building.remove(&Key::Render(id));
                        self.pipelines.remove(&id);
                        self.pipeline_commands.remove(&id).is_some()
                    }
                    Kind::ComputePipeline => {
                        self.compiler.cancel(Key::Compute(id));
                        self.building.remove(&Key::Compute(id));
                        self.computes.remove(&id);
                        self.compute_ids.remove(&id)
                    }
                    Kind::Buffer => self.buffers.remove(&id).is_some(),
                    Kind::Texture => self.textures.remove(&id).is_some(),
                    Kind::View => self.views.remove(&id).is_some(),
                    Kind::Sampler => self.samplers.remove(&id).is_some(),
                    Kind::BindGroup => self.groups.remove(&id).is_some(),
                };
                self.seqs.remove(&(kind, id));
                if !found {
                    return Err(format!("free: no {kind:?} {id}"));
                }
            }
            Command::WriteBuffer { id, offset, data } => {
                let b = self.buffers.get(&id).ok_or_else(|| format!("write: no buffer {id}"))?;
                // WebGPU's writeBuffer takes 4-byte multiples at 4-byte offsets
                if offset % 4 != 0 || offset + (data.len() as u64).next_multiple_of(4) > b.size() {
                    return Err(format!("write: buffer {id} at {offset} + {} of {}", data.len(), b.size()));
                }
                if data.len() % 4 == 0 {
                    queue.write_buffer(b, offset, data);
                } else {
                    let mut padded = data.to_vec();
                    padded.resize(data.len().next_multiple_of(4), 0);
                    queue.write_buffer(b, offset, &padded);
                }
            }
            Command::WriteTexture { id, mip, origin, size, bytes_per_row, data } => {
                let t = self.textures.get(&id).ok_or_else(|| format!("write: no texture {id}"))?;
                let (_, e) = crate::vivify::scoped(device, || {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo { texture: t, mip_level: mip, origin: wgpu::Origin3d { x: origin[0], y: origin[1], z: origin[2] }, aspect: wgpu::TextureAspect::All },
                        data,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(size[1]) },
                        wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: size[2].max(1) },
                    )
                });
                checked(e, || format!("write texture {id}"))?;
            }
            Command::CopyBuffer { src, src_offset, dst, dst_offset, size } => self.work.push((Work::Copy { src, src_offset, dst, dst_offset, size }, self.calls)),
            Command::Dispatch { pipeline, groups, count } => self.work.push((Work::Dispatch { pipeline, groups, count }, self.calls)),
            Command::OffscreenPass { color, clear, draws } => self.work.push((Work::Offscreen { color, clear, draws }, self.calls)),
            Command::Draw(d) => self.draws.push(d),
            Command::HideVanilla(h) => self.hide = h,
            Command::ScreenPass { draws, composite } => self.screen = Some((draws, composite)),
        }
        Ok(())
    }

    /// Builds render pipeline `id` from its command (pipeline_commands), in the background unless `sync_pipelines`.
    fn build_render(&mut self, device: &wgpu::Device, id: u32) -> Result<(), String> {
        let command = self.pipeline_commands.get(&id).cloned().ok_or_else(|| format!("pipeline {id}: no command"))?;
        let desc = match ext::decode_commands(&command) {
            Ok(mut c) if c.len() == 1 => match c.pop() {
                Some(Command::RenderPipeline(d)) => d,
                _ => return Err(format!("pipeline {id}: not a pipeline")),
            },
            _ => return Err(format!("pipeline {id}: its command")),
        };
        let module = self.shaders.get(&desc.shader).ok_or_else(|| format!("pipeline {id}: no shader {}", desc.shader))?.clone();
        let mut layouts = Vec::new();
        match desc.target {
            Target::Scene => layouts.push(self.frame_layout.clone()),
            Target::Screen => layouts.push(self.screen_layout.clone()),
            Target::Offscreen(_) => {}
        }
        for l in &desc.layouts {
            layouts.push(self.layouts.get(l).cloned().ok_or_else(|| format!("pipeline {id}: no layout {l}"))?);
        }
        let samples = if desc.target == Target::Scene { self.samples } else { 1 };
        let label = format!("ext{} pipeline {id}", self.tag);
        let mut labels = vec![format!("{label} x{samples}")];
        if desc.target == Target::Scene {
            labels.push(format!("{label} mirror x{samples}"));
        }
        let inputs = RenderInputs { command, module, layouts, color_format: self.color_format, depth_format: self.depth_format, samples: self.samples, label };
        let make: compile::Make = Box::new(move |device| make_pipeline(device, &inputs).map(Built::Render));
        self.building.remove(&Key::Render(id));
        match self.compiler.build(device, Key::Render(id), labels, make, self.sync_pipelines) {
            Some(built) => {
                if let Built::Render(p) = built? {
                    self.pipelines.insert(id, p);
                }
            }
            None => {
                // its draws skipped until it is built
                self.pipelines.remove(&id);
                self.building_since(Key::Render(id), Kind::RenderPipeline, id);
            }
        }
        Ok(())
    }

    /// `key` builds in the background: from the resource's creation sequence, for the latest call.
    fn building_since(&mut self, key: Key, kind: Kind, id: u32) {
        let seq = self.seqs.get(&(kind, id)).copied().unwrap_or(self.next_seq);
        self.building.insert(key, (seq, self.calls));
    }

    /// The scene pipelines again for a new sample count (as made now: work made since waits for them).
    pub fn set_samples(&mut self, device: &wgpu::Device, samples: u32) {
        if samples == self.samples {
            return;
        }
        self.samples = samples;
        let scene = |bytes: &Vec<u8>| matches!(ext::decode_commands(bytes).ok().and_then(|mut c| c.pop()), Some(Command::RenderPipeline(d)) if d.target == Target::Scene);
        let mut ids: Vec<u32> = self.pipeline_commands.iter().filter(|(_, b)| scene(b)).map(|(&id, _)| id).collect();
        ids.sort_unstable();
        for id in ids {
            self.made(Kind::RenderPipeline, id);
            if let Err(e) = self.build_render(device, id) {
                self.error(e);
            }
        }
    }
}

/// What a render pipeline's build takes, owned (natively it runs on a worker thread).
struct RenderInputs {
    /// Its RenderPipeline command.
    command: Vec<u8>,
    module: wgpu::ShaderModule,
    /// The viewer's group 0 (a scene or screen pipeline's) and the module's.
    layouts: Vec<wgpu::BindGroupLayout>,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    label: String,
}

fn make_pipeline(device: &wgpu::Device, inputs: &RenderInputs) -> Result<Pipeline, String> {
    let RenderInputs { command, module, color_format, depth_format, label, .. } = inputs;
    let desc = match ext::decode_commands(command).ok().and_then(|mut c| c.pop()) {
        Some(Command::RenderPipeline(d)) => d,
        _ => return Err(format!("{label}: its command")),
    };
    let id = desc.id;
    let layouts: Vec<Option<&wgpu::BindGroupLayout>> = inputs.layouts.iter().map(Some).collect();
    let attributes: Vec<Vec<wgpu::VertexAttribute>> = desc.buffers.iter().map(|b| b.attributes.iter().map(|a| wgpu::VertexAttribute { format: vertex_format(a.format), offset: a.offset, shader_location: a.location }).collect()).collect();
    let buffers: Vec<Option<wgpu::VertexBufferLayout>> = desc
        .buffers
        .iter()
        .zip(&attributes)
        .map(|(b, a)| Some(wgpu::VertexBufferLayout { array_stride: b.stride, step_mode: if b.instance { wgpu::VertexStepMode::Instance } else { wgpu::VertexStepMode::Vertex }, attributes: a }))
        .collect();
    let (format, samples, depth_stencil) = match desc.target {
        Target::Scene => (
            *color_format,
            inputs.samples,
            Some(wgpu::DepthStencilState {
                format: *depth_format,
                depth_write_enabled: Some(desc.depth.is_some_and(|d| d.write)),
                depth_compare: Some(desc.depth.map_or(wgpu::CompareFunction::Always, |d| compare(d.compare))),
                stencil: wgpu::StencilState::default(),
                bias: Default::default(),
            }),
        ),
        Target::Offscreen(f) => (texture_format(f), 1, None),
        Target::Screen => (*color_format, 1, None),
    };
    let targets = [Some(wgpu::ColorTargetState { format, blend: desc.blend.map(blend_state), write_mask: wgpu::ColorWrites::from_bits_truncate(desc.write_mask as u32) })];
    let cull_mode = match desc.cull {
        ext::Cull::None => None,
        ext::Cull::Front => Some(wgpu::Face::Front),
        ext::Cull::Back => Some(wgpu::Face::Back),
    };
    let (p, e) = crate::vivify::scoped(device, || {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &layouts, ..Default::default() });
        // the labels build_render polls the page's compiles by
        let make = |front_face: wgpu::FrontFace, mirror: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!("{label}{} x{samples}", if mirror { " mirror" } else { "" })),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module, entry_point: Some(desc.vertex_entry), compilation_options: Default::default(), buffers: &buffers },
                primitive: wgpu::PrimitiveState { topology: topology(desc.topology), front_face, cull_mode, ..Default::default() },
                depth_stencil: depth_stencil.clone(),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: desc.fragment_entry.map(|entry| wgpu::FragmentState { module, entry_point: Some(entry), compilation_options: Default::default(), targets: &targets }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (front, flipped) = if desc.front_ccw { (wgpu::FrontFace::Ccw, wgpu::FrontFace::Cw) } else { (wgpu::FrontFace::Cw, wgpu::FrontFace::Ccw) };
        let main = make(front, false);
        let mirror = (desc.target == Target::Scene).then(|| make(flipped, true));
        Pipeline { main, mirror, screen: desc.target == Target::Screen, groups: desc.layouts.len() }
    });
    checked(e, || format!("pipeline {id}"))?;
    Ok(p)
}

impl ExtRenderer {
    /// The queued dispatches, copies and offscreen passes, in order; those touching anything made at or after the oldest
    /// pipeline still building are held, in order, for a later frame.
    pub fn encode_work(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let oldest = self.oldest_building();
        let mut errors = Vec::new();
        let mut held = Vec::new();
        for (w, call) in std::mem::take(&mut self.work) {
            if oldest.is_some_and(|from| self.work_young(&w, from)) {
                held.push((w, call));
                continue;
            }
            match w {
                Work::Dispatch { pipeline, groups, count } => {
                    let Some(p) = self.computes.get(&pipeline) else {
                        errors.push(format!("dispatch: no compute pipeline {pipeline}"));
                        continue;
                    };
                    let Some(bound) = groups.iter().map(|g| self.groups.get(g)).collect::<Option<Vec<_>>>() else {
                        errors.push(format!("dispatch {pipeline}: a missing bind group"));
                        continue;
                    };
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("ext dispatch"), timestamp_writes: None });
                    pass.set_pipeline(p);
                    for (i, g) in bound.into_iter().enumerate() {
                        pass.set_bind_group(i as u32, g, &[]);
                    }
                    pass.dispatch_workgroups(count[0], count[1], count[2]);
                }
                Work::Copy { src, src_offset, dst, dst_offset, size } => match (self.buffers.get(&src), self.buffers.get(&dst)) {
                    (Some(s), Some(d)) => encoder.copy_buffer_to_buffer(s, src_offset, d, dst_offset, Some(size)),
                    _ => errors.push(format!("copy: no buffer {src} or {dst}")),
                },
                Work::Offscreen { color, clear, draws } => {
                    let Some(view) = self.views.get(&color) else {
                        errors.push(format!("offscreen pass: no view {color}"));
                        continue;
                    };
                    let load = clear.map_or(wgpu::LoadOp::Load, |c| wgpu::LoadOp::Clear(wgpu::Color { r: c[0] as f64, g: c[1] as f64, b: c[2] as f64, a: c[3] as f64 }));
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("ext offscreen"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                        ..Default::default()
                    });
                    for d in &draws {
                        if let Err(e) = self.draw(&mut pass, d, Host::Offscreen) {
                            errors.push(e);
                        }
                    }
                }
            }
        }
        self.work = held;
        for e in errors {
            self.error(e);
        }
    }

    /// The scene draws of render queues `queues` for a view, the frame group at group 0.
    pub fn encode_scene<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, queues: Range<i32>, view: ext::ViewKind, frame: &'p wgpu::BindGroup) {
        if self.failed.is_some() {
            return;
        }
        let a = self.draws.partition_point(|d| d.queue < queues.start);
        let b = self.draws.partition_point(|d| d.queue < queues.end);
        let bit = 1u8 << view as u8;
        for d in self.draws[a..b].iter().filter(|d| d.views & bit != 0) {
            // an unknown id was reported when the answer ran; a pipeline still building: skipped
            let _ = self.draw(pass, d, Host::Scene(view, frame));
        }
    }

    /// The frame has a screen pass with draws, none of them waiting on a pipeline still building (held as work is).
    pub fn has_screen_pass(&self) -> bool {
        let oldest = self.oldest_building();
        let ready = |d: &ext::Draw| self.pipelines.contains_key(&d.pipeline) && !oldest.is_some_and(|from| self.draw_young(d, from));
        self.failed.is_none() && self.screen.as_ref().is_some_and(|(draws, composite)| !draws.is_empty() && draws.iter().chain(composite).all(ready))
    }

    pub fn screen_layout(&self) -> &wgpu::BindGroupLayout {
        &self.screen_layout
    }

    /// The screen pass's draws into the cleared scene target, the main view's frame group at group 0.
    pub fn encode_screen_draws<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, frame: &'p wgpu::BindGroup) {
        for d in self.screen.iter().flat_map(|(draws, _)| draws) {
            let _ = self.draw(pass, d, Host::Scene(ext::ViewKind::Main, frame));
        }
    }

    /// The screen pass's composite over the frame, the screen group at group 0.
    pub fn encode_screen_composite<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, screen: &'p wgpu::BindGroup) {
        for d in self.screen.iter().flat_map(|(_, composite)| composite) {
            let _ = self.draw(pass, d, Host::Screen(screen));
        }
    }

    fn draw<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, d: &ext::Draw, host: Host<'p>) -> Result<(), String> {
        let p = self.pipelines.get(&d.pipeline).ok_or_else(|| format!("draw: no pipeline {}", d.pipeline))?;
        let pipeline = match host {
            Host::Scene(ext::ViewKind::Mirror, _) => p.mirror.as_ref().ok_or_else(|| format!("draw: pipeline {} isn't a scene pipeline", d.pipeline))?,
            Host::Scene(..) => {
                if p.mirror.is_none() {
                    return Err(format!("draw: pipeline {} isn't a scene pipeline", d.pipeline));
                }
                &p.main
            }
            Host::Screen(_) => {
                if !p.screen {
                    return Err(format!("draw: pipeline {} isn't a screen pipeline", d.pipeline));
                }
                &p.main
            }
            Host::Offscreen => &p.main,
        };
        if d.groups.len() != p.groups {
            return Err(format!("draw: pipeline {} takes {} groups, not {}", d.pipeline, p.groups, d.groups.len()));
        }
        let groups = d.groups.iter().map(|g| self.groups.get(g).ok_or_else(|| format!("draw: no bind group {g}"))).collect::<Result<Vec<_>, _>>()?;
        let vertex = d.vertex.iter().map(|s| self.buffers.get(&s.buffer).map(|b| b.slice(s.offset..)).ok_or_else(|| format!("draw: no buffer {}", s.buffer))).collect::<Result<Vec<_>, _>>()?;
        let index = match d.index {
            Some(ix) => Some((self.buffers.get(&ix.buffer).ok_or_else(|| format!("draw: no index buffer {}", ix.buffer))?.slice(ix.offset..), ix.format)),
            None => None,
        };
        pass.set_pipeline(pipeline);
        let first = match host {
            Host::Scene(_, group) | Host::Screen(group) => {
                pass.set_bind_group(0, group, &[]);
                1
            }
            Host::Offscreen => 0,
        };
        for (i, g) in groups.into_iter().enumerate() {
            pass.set_bind_group(first + i as u32, g, &[]);
        }
        for (i, s) in vertex.into_iter().enumerate() {
            pass.set_vertex_buffer(i as u32, s);
        }
        let instances = d.first_instance..d.first_instance + d.instances;
        match index {
            Some((slice, format)) => {
                pass.set_index_buffer(slice, index_format(format));
                pass.draw_indexed(d.first..d.first + d.count, d.base_vertex, instances);
            }
            None => pass.draw(d.first..d.first + d.count, instances),
        }
        Ok(())
    }
}

/// A replay note event and the frame BeatLeader's replayer raises it in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtEvent {
    /// When it leaves the replayer's queue (ReplayNoteEvent::queue_time: its CutTime, a running maximum).
    pub queue: f32,
    /// The song time of the frame that raises it ([`delivery`]).
    pub at: f32,
    /// That frame is a freeze's crossing frame: the first frozen frame after it raises it.
    pub after_crossing: bool,
    pub event: ext::NoteEvent,
}

/// The frame of `timeline` that raises an event leaving the replayer's queue at `queue`: the frame after the first
/// frame at or past it (ReplayBeatmapEventsProcessor ticks before the song time moves), the cut effects' rule; and
/// whether that frame is a freeze's crossing frame, whose event the first frozen frame raises. On a pcref run's clock an
/// event before its first frame or in a stretch without frames (more than MAX_STEP: a clock kept only around its
/// captures) was raised in one of the frames the clock left out: `queue` itself. (A replay's recorded frames are all
/// the game's.)
pub fn delivery(timeline: &crate::objects::shockwave::Timeline<'_>, queue: f32) -> (f32, bool) {
    let f = timeline.times;
    let k = f.partition_point(|&x| x < queue);
    let unheld = timeline.run_clock
        && match k {
            _ if k >= f.len() => false,
            0 => queue < f[0],
            _ => f[k] - f[k - 1] > MAX_STEP,
        };
    if unheld {
        return (queue, false);
    }
    let (at, seen) = timeline.delivery(queue);
    (at, at == seen && timeline.is_freeze_crossing(seen))
}

/// The replay's note events for the module's frames, by delivery on `timeline` (the cut effects' frames: a pcref run's,
/// else the replay's recorded ones), equal deliveries in the replayer's queue order: the cutting saber or the missed
/// note's color, and a good cut's scores by the game's rules (CutScoreBuffer, the scoring type of the id form the event
/// matched).
pub fn note_events(level: &bsr_game::Level, notes: &[bsr_format::bsor::NoteEvent], timeline: &crate::objects::shockwave::Timeline<'_>) -> Vec<ExtEvent> {
    use bsr_format::beatmap::ColorType;
    use bsr_format::bsor::NoteEventType;
    use bsr_game::timerow::{GameplayType, ScoringType};
    let mut out: Vec<ExtEvent> = level
        .replay
        .events
        .iter()
        .enumerate()
        .filter(|(_, ev)| !ev.event_time.is_nan())
        .filter_map(|(e, ev)| {
            let note = level.event_note(e).map(|n| &level.notes[n as usize]);
            // an event no map note matched: its BeatLeader id's scoring type (old ids carry none: Normal) and color
            let scoring = match note {
                Some(_) => level.event_scoring(e),
                None if ev.id >= 10_000 => ScoringType::from_value(ev.id / 10_000 - 2),
                None => Some(ScoringType::Normal),
            };
            let definition = scoring.and_then(bsr_game::scoring::score_definition);
            let bomb = ev.is_bomb || note.is_some_and(|n| n.gameplay == GameplayType::Bomb);
            let color = match note.map(|n| n.color) {
                Some(ColorType::A) => 0,
                Some(ColorType::B) => 1,
                Some(ColorType::None) => 255,
                None => match ev.id.rem_euclid(100) / 10 {
                    c @ 0..=1 => c as u8,
                    _ => 255,
                },
            };
            let saber = if (0..=1).contains(&ev.saber_type) { ev.saber_type as u8 } else { 255 };
            let (kind, hand) = match ev.event_type {
                NoteEventType::Good | NoteEventType::Bad | NoteEventType::Bomb if bomb => (ext::NoteEventKind::Bomb, saber),
                NoteEventType::Good => (ext::NoteEventKind::Good, saber),
                NoteEventType::Bad => (ext::NoteEventKind::Bad, saber),
                NoteEventType::Bomb => (ext::NoteEventKind::Bomb, saber),
                NoteEventType::Miss => (ext::NoteEventKind::Miss, if bomb { 255 } else { color }),
                NoteEventType::Other(_) => return None,
            };
            let cut = notes.get(ev.index as usize).and_then(|n| n.cut.as_ref()).filter(|_| matches!(ev.event_type, NoteEventType::Good | NoteEventType::Bad));
            let ([before, after, accuracy], total) = match (kind, definition, cut) {
                (ext::NoteEventKind::Good, Some(d), Some(c)) => bsr_game::scoring::cut_score(&d, c.before_cut_rating, c.after_cut_rating, c.cut_distance_to_center),
                _ => ([0; 3], 0),
            };
            let points = |v: i32| v.max(0) as u32;
            let event = ext::NoteEvent {
                kind,
                hand,
                song_time: ev.event_time,
                scored: definition.is_some(),
                before: points(before),
                after: points(after),
                accuracy: points(accuracy),
                total: points(total),
                center_distance: cut.map_or(0.0, |c| c.cut_distance_to_center),
            };
            let (at, after_crossing) = delivery(timeline, ev.queue_time);
            Some(ExtEvent { queue: ev.queue_time, at, after_crossing, event })
        })
        .collect();
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// The events' deliveries again on `timeline` (a streamed replay's frames arrived).
pub fn redeliver(events: &mut [ExtEvent], timeline: &crate::objects::shockwave::Timeline<'_>) {
    for e in events.iter_mut() {
        (e.at, e.after_crossing) = delivery(timeline, e.queue);
    }
    events.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.queue.total_cmp(&b.queue)));
}

/// The replay's custom data, the level's timing and the session for the module: `modifiers` the replay's, `scheme`
/// the saber colors A and B (gamma), `fpfc` the game runs without an HMD.
pub fn replay_info<'a>(level: &bsr_game::Level, custom_data: &'a [bsr_format::bsor::CustomDataEntry], song_duration: f32, modifiers: &'a str, scheme: [[f32; 4]; 2], fpfc: bool) -> ext::ReplayInfo<'a> {
    let movement = &level.movement;
    let timeline = &level.timeline;
    let bpm = if timeline.regions.is_empty() { vec![[0.0, timeline.start_bpm]] } else { timeline.regions.iter().map(|r| [r.start_time, r.bpm]).collect() };
    let notes = level.notes.iter().filter(|n| n.gameplay != bsr_game::timerow::GameplayType::Bomb && !n.fake);
    ext::ReplayInfo {
        blobs: custom_data.iter().map(|e| ext::Blob { key: &e.key, data: &e.data }).collect(),
        bpm,
        note_jump_duration: 2.0 * movement.half_jump_duration_in_beats * movement.one_beat_duration,
        song_duration,
        last_note_time: notes.fold(0.0, |last, n| if n.time > last { n.time } else { last }),
        modifiers,
        scheme,
        fpfc,
    }
}

/// A SetupDocument's lists (BeatLeader's profile setups, the mod's EquippedPresets) by key, with their category and
/// hand.
pub const SETUP_LISTS: [(&str, u8, u8); 11] = {
    use ext::category::*;
    [
        ("leftSabers", SABERS, 0),
        ("rightSabers", SABERS, 1),
        ("leftNotes", NOTES, 0),
        ("rightNotes", NOTES, 1),
        ("bombs", BOMBS, 0),
        ("leftControllers", CONTROLLERS, 0),
        ("rightControllers", CONTROLLERS, 1),
        ("leftMenu", MENU, 0),
        ("rightMenu", MENU, 1),
        ("platform", PLATFORM, 0),
        ("headset", HEADSET, 0),
    ]
};

/// A SetupDocument group's settings (`colorSettings`, `tweaks`, `ignoreSmoothing`, `visibility`), clamped as BeatLeader
/// stores them; a missing value is the mod's identity (a missing visibility: Everything).
pub fn group_settings(g: &serde_json::Value) -> ext::GroupSettings {
    let num = |v: &serde_json::Value, lo: f64, hi: f64, d: f32| v.as_f64().filter(|x| x.is_finite()).map_or(d, |x| x.clamp(lo, hi) as f32);
    let enum4 = |v: &serde_json::Value| v.as_u64().filter(|&x| x <= 3).unwrap_or(0) as u8;
    let flag = |v: &serde_json::Value, d: bool| v.as_bool().unwrap_or(d);
    let c = &g["colorSettings"];
    let color = ext::ColorSettings {
        ty: enum4(&c["type"]),
        hue: num(&c["hue"], -1.0, 1.0, 0.0),
        saturation: num(&c["saturation"], 0.0, 10.0, 1.0),
        value: num(&c["value"], 0.0, 10.0, 1.0),
        hue_shift_per_second: num(&c["hueShiftPerSecond"], -10.0, 10.0, 0.0),
        fake_glow_multiplier: num(&c["fakeGlowMultiplier"], 0.0, 10.0, 1.0),
        color_source: enum4(&c["colorSource"]),
    };
    let t = &g["tweaks"];
    let tweak = |k: &str| num(&t[k], 0.0, 10.0, 1.0);
    let tweaks = ext::Tweaks {
        scale: tweak("scaleMultiplier"),
        thickness: tweak("thicknessMultiplier"),
        blur: tweak("blurMultiplier"),
        trail_length: tweak("trailLengthMultiplier"),
        trail_width: tweak("trailWidthMultiplier"),
        particles_count: tweak("particlesCountMultiplier"),
        distortion: tweak("distortionMultiplier"),
    };
    let v = &g["visibility"];
    let e = ext::Visibility::EVERYTHING;
    let visibility = if v.is_object() {
        ext::Visibility {
            mode: u8::from(v["mode"].as_u64() == Some(1)),
            hmd: flag(&v["hmd"], e.hmd),
            desktop: flag(&v["desktop"], e.desktop),
            reflections: flag(&v["reflections"], e.reflections),
            layer_override: v["layerOverride"].as_u64().filter(|&l| l <= 31).map(|l| l as u8),
            in_game: flag(&v["inGame"], e.in_game),
            in_menu: flag(&v["inMenu"], e.in_menu),
            in_vr: flag(&v["inVR"], e.in_vr),
            in_fpfc: flag(&v["inFPFC"], e.in_fpfc),
        }
    } else {
        e
    };
    ext::GroupSettings { color, tweaks, ignore_smoothing: g["ignoreSmoothing"].as_bool() == Some(true), visibility }
}

/// One group of a SetupDocument: its slot, its preset and file ids, its settings, and a local preset file (`file`, a
/// field of bsr-shot's setups, beside or in place of the ids).
#[derive(Clone, Debug, PartialEq)]
pub struct SetupGroup {
    pub slot: ext::Slot,
    pub preset_id: u64,
    pub file_id: u64,
    pub file: Option<String>,
    pub settings: ext::GroupSettings,
}

/// The groups of a SetupDocument (`{version, equipped: {leftSabers: [...], ...}}`), each list's first
/// [`ext::MAX_GROUPS`]; a group naming no file (neither a fileId nor a file) is left out, as BeatLeader does.
pub fn setup_groups(doc: &serde_json::Value) -> Vec<SetupGroup> {
    let mut out = Vec::new();
    for (key, category, hand) in SETUP_LISTS {
        let Some(list) = doc["equipped"][key].as_array() else { continue };
        let groups = list.iter().filter(|g| g["fileId"].as_u64().is_some_and(|f| f > 0) || g["file"].is_string());
        for (index, g) in groups.take(ext::MAX_GROUPS as usize).enumerate() {
            out.push(SetupGroup {
                slot: ext::Slot { category, hand, index: index as u8 },
                preset_id: g["presetId"].as_u64().unwrap_or(0),
                file_id: g["fileId"].as_u64().unwrap_or(0),
                file: g["file"].as_str().map(str::to_owned),
                settings: group_settings(g),
            });
        }
    }
    out
}

/// The game state the module's drivers read (as ReeSabers' replay host scores it): misses without the wall entries, no
/// relative score before the first scored note. `walls`: the replay's wall entries.
pub fn game_state(score: &bsr_game::scoring::ScoreState, walls: &[bsr_format::bsor::WallEvent]) -> ext::GameState {
    // the scoring takes a wall entry at the first frame at or after it: those up to the state's time are in its mistakes
    let entered = walls.iter().filter(|w| w.time <= score.time).count() as i32;
    ext::GameState {
        combo: score.combo.max(0) as u32,
        multiplier: score.multiplier.max(0) as u32,
        energy: score.energy,
        misses: (score.mistakes - entered).max(0) as u32,
        relative_score: if score.max_score > 0 { score.score as f32 / score.max_score as f32 } else { 0.0 },
    }
}

/// The calls done of `calls` made: those before the oldest of `unready` (calls with a pipeline building or work not
/// run), all with none.
fn calls_ready(calls: u64, unready: impl Iterator<Item = u64>) -> u64 {
    unready.min().map_or(calls, |call| call.saturating_sub(1))
}

/// The window from `at`: IN_PLACE_WINDOW bytes, fewer at the answer's end.
fn fill_window(answer: &dyn AnswerBytes, window: &mut Vec<u8>, window_at: &mut usize, at: usize) {
    let m = IN_PLACE_WINDOW.min(answer.len() - at);
    window.resize(m, 0);
    answer.read(at, window);
    *window_at = at;
}

fn checked(e: Option<String>, what: impl FnOnce() -> String) -> Result<(), String> {
    match e {
        Some(e) => Err(format!("{}: {}", what(), crate::vivify::one_line(&e))),
        None => Ok(()),
    }
}

fn texture_format(f: ext::TextureFormat) -> wgpu::TextureFormat {
    use ext::TextureFormat as F;
    use wgpu::TextureFormat as W;
    match f {
        F::R8Unorm => W::R8Unorm,
        F::Rg8Unorm => W::Rg8Unorm,
        F::Rgba8Unorm => W::Rgba8Unorm,
        F::Rgba8UnormSrgb => W::Rgba8UnormSrgb,
        F::R16Float => W::R16Float,
        F::Rg16Float => W::Rg16Float,
        F::Rgba16Float => W::Rgba16Float,
        F::R32Float => W::R32Float,
        F::Rg32Float => W::Rg32Float,
        F::Rgba32Float => W::Rgba32Float,
        F::R32Uint => W::R32Uint,
        F::Rg32Uint => W::Rg32Uint,
        F::Rgba32Uint => W::Rgba32Uint,
        F::Rg11b10Ufloat => W::Rg11b10Ufloat,
    }
}

fn view_dimension(d: ext::TextureDim) -> wgpu::TextureViewDimension {
    match d {
        ext::TextureDim::D2 => wgpu::TextureViewDimension::D2,
        ext::TextureDim::D2Array => wgpu::TextureViewDimension::D2Array,
        ext::TextureDim::Cube => wgpu::TextureViewDimension::Cube,
        ext::TextureDim::CubeArray => wgpu::TextureViewDimension::CubeArray,
        ext::TextureDim::D3 => wgpu::TextureViewDimension::D3,
    }
}

fn texture_usage(u: u8) -> wgpu::TextureUsages {
    let mut out = wgpu::TextureUsages::COPY_DST;
    if u & ext::texture_usage::SAMPLED != 0 {
        out |= wgpu::TextureUsages::TEXTURE_BINDING;
    }
    if u & ext::texture_usage::RENDER != 0 {
        out |= wgpu::TextureUsages::RENDER_ATTACHMENT;
    }
    if u & ext::texture_usage::STORAGE != 0 {
        out |= wgpu::TextureUsages::STORAGE_BINDING;
    }
    if u & ext::texture_usage::COPY_SRC != 0 {
        out |= wgpu::TextureUsages::COPY_SRC;
    }
    out
}

fn buffer_usage(u: u8) -> wgpu::BufferUsages {
    use ext::buffer_usage as B;
    let mut out = wgpu::BufferUsages::COPY_DST;
    for (bit, usage) in [
        (B::VERTEX, wgpu::BufferUsages::VERTEX),
        (B::INDEX, wgpu::BufferUsages::INDEX),
        (B::UNIFORM, wgpu::BufferUsages::UNIFORM),
        (B::STORAGE, wgpu::BufferUsages::STORAGE),
        (B::INDIRECT, wgpu::BufferUsages::INDIRECT),
        (B::COPY_SRC, wgpu::BufferUsages::COPY_SRC),
    ] {
        if u & bit != 0 {
            out |= usage;
        }
    }
    out
}

fn stages(v: u8) -> wgpu::ShaderStages {
    let mut out = wgpu::ShaderStages::NONE;
    if v & ext::stage::VERTEX != 0 {
        out |= wgpu::ShaderStages::VERTEX;
    }
    if v & ext::stage::FRAGMENT != 0 {
        out |= wgpu::ShaderStages::FRAGMENT;
    }
    if v & ext::stage::COMPUTE != 0 {
        out |= wgpu::ShaderStages::COMPUTE;
    }
    out
}

fn layout_entry(e: &ext::LayoutEntry) -> wgpu::BindGroupLayoutEntry {
    let ty = match e.ty {
        ext::BindingType::Uniform => wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        ext::BindingType::Storage { read_only } => wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
        ext::BindingType::Texture { sample, dim, multisampled } => wgpu::BindingType::Texture {
            sample_type: match sample {
                ext::SampleType::Float => wgpu::TextureSampleType::Float { filterable: true },
                ext::SampleType::UnfilterableFloat => wgpu::TextureSampleType::Float { filterable: false },
                ext::SampleType::Depth => wgpu::TextureSampleType::Depth,
                ext::SampleType::Sint => wgpu::TextureSampleType::Sint,
                ext::SampleType::Uint => wgpu::TextureSampleType::Uint,
            },
            view_dimension: view_dimension(dim),
            multisampled,
        },
        ext::BindingType::StorageTexture { format, access, dim } => wgpu::BindingType::StorageTexture {
            access: match access {
                ext::StorageAccess::WriteOnly => wgpu::StorageTextureAccess::WriteOnly,
                ext::StorageAccess::ReadOnly => wgpu::StorageTextureAccess::ReadOnly,
                ext::StorageAccess::ReadWrite => wgpu::StorageTextureAccess::ReadWrite,
            },
            format: texture_format(format),
            view_dimension: view_dimension(dim),
        },
        ext::BindingType::Sampler(k) => wgpu::BindingType::Sampler(match k {
            ext::SamplerKind::Filtering => wgpu::SamplerBindingType::Filtering,
            ext::SamplerKind::NonFiltering => wgpu::SamplerBindingType::NonFiltering,
            ext::SamplerKind::Comparison => wgpu::SamplerBindingType::Comparison,
        }),
    };
    wgpu::BindGroupLayoutEntry { binding: e.binding, visibility: stages(e.visibility), ty, count: None }
}

fn address_mode(a: ext::AddressMode) -> wgpu::AddressMode {
    match a {
        ext::AddressMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        ext::AddressMode::Repeat => wgpu::AddressMode::Repeat,
        ext::AddressMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
    }
}

fn filter_mode(f: ext::FilterMode) -> wgpu::FilterMode {
    match f {
        ext::FilterMode::Nearest => wgpu::FilterMode::Nearest,
        ext::FilterMode::Linear => wgpu::FilterMode::Linear,
    }
}

fn mipmap_filter_mode(f: ext::FilterMode) -> wgpu::MipmapFilterMode {
    match f {
        ext::FilterMode::Nearest => wgpu::MipmapFilterMode::Nearest,
        ext::FilterMode::Linear => wgpu::MipmapFilterMode::Linear,
    }
}

fn compare(c: ext::Compare) -> wgpu::CompareFunction {
    use ext::Compare as C;
    use wgpu::CompareFunction as W;
    match c {
        C::Never => W::Never,
        C::Less => W::Less,
        C::Equal => W::Equal,
        C::LessEqual => W::LessEqual,
        C::Greater => W::Greater,
        C::NotEqual => W::NotEqual,
        C::GreaterEqual => W::GreaterEqual,
        C::Always => W::Always,
    }
}

fn vertex_format(f: ext::VertexFormat) -> wgpu::VertexFormat {
    use ext::VertexFormat as F;
    use wgpu::VertexFormat as W;
    match f {
        F::Float32 => W::Float32,
        F::Float32x2 => W::Float32x2,
        F::Float32x3 => W::Float32x3,
        F::Float32x4 => W::Float32x4,
        F::Uint32 => W::Uint32,
        F::Uint32x2 => W::Uint32x2,
        F::Uint32x3 => W::Uint32x3,
        F::Uint32x4 => W::Uint32x4,
        F::Sint32 => W::Sint32,
        F::Sint32x2 => W::Sint32x2,
        F::Sint32x3 => W::Sint32x3,
        F::Sint32x4 => W::Sint32x4,
        F::Unorm8x4 => W::Unorm8x4,
        F::Uint8x4 => W::Uint8x4,
        F::Float16x2 => W::Float16x2,
        F::Float16x4 => W::Float16x4,
        F::Uint16x2 => W::Uint16x2,
        F::Uint16x4 => W::Uint16x4,
        F::Unorm16x2 => W::Unorm16x2,
        F::Unorm16x4 => W::Unorm16x4,
    }
}

fn topology(t: ext::Topology) -> wgpu::PrimitiveTopology {
    match t {
        ext::Topology::TriangleList => wgpu::PrimitiveTopology::TriangleList,
        ext::Topology::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
        ext::Topology::LineList => wgpu::PrimitiveTopology::LineList,
        ext::Topology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
        ext::Topology::PointList => wgpu::PrimitiveTopology::PointList,
    }
}

fn index_format(f: ext::IndexFormat) -> wgpu::IndexFormat {
    match f {
        ext::IndexFormat::Uint16 => wgpu::IndexFormat::Uint16,
        ext::IndexFormat::Uint32 => wgpu::IndexFormat::Uint32,
    }
}

fn blend_state(b: ext::Blend) -> wgpu::BlendState {
    let factor = |f: ext::BlendFactor| {
        use ext::BlendFactor as F;
        use wgpu::BlendFactor as W;
        match f {
            F::Zero => W::Zero,
            F::One => W::One,
            F::Src => W::Src,
            F::OneMinusSrc => W::OneMinusSrc,
            F::SrcAlpha => W::SrcAlpha,
            F::OneMinusSrcAlpha => W::OneMinusSrcAlpha,
            F::Dst => W::Dst,
            F::OneMinusDst => W::OneMinusDst,
            F::DstAlpha => W::DstAlpha,
            F::OneMinusDstAlpha => W::OneMinusDstAlpha,
            F::SrcAlphaSaturated => W::SrcAlphaSaturated,
        }
    };
    let component = |c: ext::BlendComponent| wgpu::BlendComponent {
        src_factor: factor(c.src),
        dst_factor: factor(c.dst),
        operation: match c.op {
            ext::BlendOp::Add => wgpu::BlendOperation::Add,
            ext::BlendOp::Subtract => wgpu::BlendOperation::Subtract,
            ext::BlendOp::ReverseSubtract => wgpu::BlendOperation::ReverseSubtract,
            ext::BlendOp::Min => wgpu::BlendOperation::Min,
            ext::BlendOp::Max => wgpu::BlendOperation::Max,
        },
    };
    wgpu::BlendState { color: component(b.color), alpha: component(b.alpha) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::shockwave::Timeline;

    #[test]
    fn deliveries_follow_the_replayer() {
        // a pcref clock kept around two captures (10.0 and 20.0, freezes there), 0.1 s frames
        let mut times: Vec<f32> = (0..=10).map(|k| 9.0 + k as f32 * 0.1).collect();
        times.extend((0..=10).map(|k| 19.0 + k as f32 * 0.1));
        let freezes = [times[10], times[21]];
        let run = Timeline { times: &times, dts: None, freezes: &freezes, run_clock: true };
        // the frame after the first frame at or past the cut
        assert_eq!(delivery(&run, 9.25), (times[4], false));
        // the crossing frame reaches it: the first frozen frame after it
        assert_eq!(delivery(&run, 9.95), (times[10], true));
        // before the clock and between its windows: raised in frames the clock left out
        assert_eq!(delivery(&run, 3.0), (3.0, false));
        assert_eq!(delivery(&run, 8.95), (8.95, false));
        assert_eq!(delivery(&run, 15.0), (15.0, false));
        // at the clock's first frame: the frame after it
        assert_eq!(delivery(&run, 9.0), (times[1], false));
        // a replay's recorded frames are the game's, gaps too
        let replay = Timeline { times: &times, dts: None, freezes: &[], run_clock: false };
        assert_eq!(delivery(&replay, 15.0), (times[12], false));
    }

    #[test]
    fn setup_groups_read_a_setup_document() {
        let doc: serde_json::Value = serde_json::from_str(
            r#"{"version": 1, "equipped": {
                "leftSabers": [{"presetId": 5, "fileId": 9, "colorSettings": {"type": 1, "hue": 3, "value": 2}, "tweaks": {"thicknessMultiplier": 2, "blurMultiplier": 11}},
                               {"presetId": 6, "fileId": 0}, {"file": "a.json", "visibility": {"mode": 1, "layerOverride": null, "inFPFC": false}}],
                "bombs": [{"presetId": 7, "fileId": 8, "ignoreSmoothing": true}],
                "unknown": [{"fileId": 1}]}}"#,
        )
        .unwrap();
        let groups = setup_groups(&doc);
        assert_eq!(groups.len(), 3);
        let g = &groups[0];
        assert_eq!((g.slot, g.preset_id, g.file_id), (ext::Slot { category: ext::category::SABERS, hand: 0, index: 0 }, 5, 9));
        // clamped as BeatLeader stores it; missing values the identity
        assert_eq!(g.settings.color, ext::ColorSettings { ty: 1, hue: 1.0, value: 2.0, ..ext::ColorSettings::IDENTITY });
        assert_eq!(g.settings.tweaks, ext::Tweaks { thickness: 2.0, blur: 10.0, ..ext::Tweaks::IDENTITY });
        assert_eq!(g.settings.visibility, ext::Visibility::EVERYTHING);
        // a group naming no file is left out; the next one takes its place
        assert_eq!((groups[1].slot.index, groups[1].file.as_deref()), (1, Some("a.json")));
        assert_eq!(groups[1].settings.visibility, ext::Visibility { mode: 1, in_fpfc: false, ..ext::Visibility::EVERYTHING });
        assert_eq!((groups[2].slot, groups[2].settings.ignore_smoothing), (ext::Slot { category: ext::category::BOMBS, hand: 0, index: 0 }, true));
    }

    #[test]
    fn calls_ready_stop_before_the_oldest_unready_call() {
        // nothing building, no work waiting: every call
        assert_eq!(calls_ready(10, std::iter::empty()), 10);
        // pipelines of calls 9 and 7 building (or their work held): up to 6
        assert_eq!(calls_ready(10, [9, 7].into_iter()), 6);
        // the Hello's own
        assert_eq!(calls_ready(1, [1].into_iter()), 0);
    }
}
