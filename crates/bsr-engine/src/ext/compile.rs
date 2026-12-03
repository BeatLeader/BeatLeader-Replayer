//! An extension module's pipelines built off the frame thread: natively on worker threads, on the page through the
//! browser's asynchronous compile (async_pipelines.rs). A module's load compiles for seconds in D3D12's FXC or Metal's
//! first compile, and Chrome compiles a synchronous `createRenderPipeline` inline in the GPU process, every frame behind
//! it waiting.

use std::collections::HashMap;
#[cfg(target_arch = "wasm32")]
use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Render(u32),
    Compute(u32),
}

pub(super) enum Built {
    Render(super::Pipeline),
    Compute(wgpu::ComputePipeline),
}

/// A pipeline's build from owned inputs: run on a worker thread natively; on the page twice, the first call starting
/// the browser's compile, the second taking the compiled pipeline by its labels.
#[cfg(not(target_arch = "wasm32"))]
pub(super) type Make = Box<dyn Fn(&wgpu::Device) -> Result<Built, String> + Send>;
#[cfg(target_arch = "wasm32")]
pub(super) type Make = Box<dyn Fn(&wgpu::Device) -> Result<Built, String>>;

struct Entry {
    /// The build's number: a worker's result for an older build of the key is dropped.
    #[cfg(not(target_arch = "wasm32"))]
    seq: u64,
    #[cfg(not(target_arch = "wasm32"))]
    cancel: Arc<AtomicBool>,
    #[cfg(target_arch = "wasm32")]
    make: Make,
    /// The browser's labels of the build's pipelines (async_pipelines.rs's keys: a compute pipeline's `compute:`).
    #[cfg(target_arch = "wasm32")]
    labels: Vec<String>,
    #[cfg(target_arch = "wasm32")]
    started: bool,
}

pub(super) struct Compiler {
    pending: HashMap<Key, Entry>,
    #[cfg(not(target_arch = "wasm32"))]
    next: u64,
    /// The builds since nothing was pending: when the first started (ms), how many finished.
    wave: Option<(f64, usize)>,
    #[cfg(not(target_arch = "wasm32"))]
    epoch: std::time::Instant,
    #[cfg(not(target_arch = "wasm32"))]
    pool: Option<Pool>,
    /// No worker thread could be started: every build at once.
    #[cfg(not(target_arch = "wasm32"))]
    no_threads: bool,
    #[cfg(target_arch = "wasm32")]
    web: Option<crate::async_pipelines::AsyncPipelines>,
    /// The builds not started yet, in order (the browser's compiles run a few at a time).
    #[cfg(target_arch = "wasm32")]
    order: VecDeque<Key>,
}

impl Compiler {
    pub(super) fn new(device: &wgpu::Device) -> Compiler {
        #[cfg(target_arch = "wasm32")]
        let web = crate::async_pipelines::AsyncPipelines::new(device);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = device;
        Compiler {
            pending: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            next: 0,
            wave: None,
            #[cfg(not(target_arch = "wasm32"))]
            epoch: std::time::Instant::now(),
            #[cfg(not(target_arch = "wasm32"))]
            pool: None,
            #[cfg(not(target_arch = "wasm32"))]
            no_threads: false,
            #[cfg(target_arch = "wasm32")]
            web,
            #[cfg(target_arch = "wasm32")]
            order: VecDeque::new(),
        }
    }

    /// The builds not finished.
    pub(super) fn pending(&self) -> usize {
        self.pending.len()
    }

    fn now(&self) -> f64 {
        #[cfg(not(target_arch = "wasm32"))]
        return self.epoch.elapsed().as_secs_f64() * 1000.0;
        #[cfg(target_arch = "wasm32")]
        return self.web.as_ref().map_or(0.0, |w| w.now_ms());
    }

    /// Builds `key` (a build of it still pending is dropped): at once when `now` or when there is nowhere else to
    /// build it (the result), else in the background (None: [`Self::poll`] gives the result).
    pub(super) fn build(&mut self, device: &wgpu::Device, key: Key, labels: Vec<String>, make: Make, now: bool) -> Option<Result<Built, String>> {
        self.cancel(key);
        if now {
            return Some(make(device));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = labels;
            let seq = self.next;
            self.next += 1;
            if self.pool.is_none() && !self.no_threads {
                self.pool = Pool::new(device);
                self.no_threads = self.pool.is_none();
            }
            let Some(pool) = &self.pool else { return Some(make(device)) };
            let cancel = Arc::new(AtomicBool::new(false));
            if let Err(mpsc::SendError(job)) = pool.jobs.send(Job { key, seq, cancel: cancel.clone(), make }) {
                return Some((job.make)(device));
            }
            self.pending.insert(key, Entry { seq, cancel });
        }
        #[cfg(target_arch = "wasm32")]
        {
            if self.web.is_none() {
                return Some(make(device));
            }
            self.pending.insert(key, Entry { make, labels, started: false });
            self.order.push_back(key);
        }
        let at = self.now();
        self.wave.get_or_insert((at, 0));
        #[cfg(target_arch = "wasm32")]
        self.start(device);
        None
    }

    /// Drops a pending build of `key`.
    pub(super) fn cancel(&mut self, key: Key) {
        let Some(e) = self.pending.remove(&key) else { return };
        #[cfg(not(target_arch = "wasm32"))]
        e.cancel.store(true, Ordering::Relaxed);
        #[cfg(target_arch = "wasm32")]
        if let (true, Some(web)) = (e.started, &self.web) {
            web.drop_labels(&e.labels);
        }
    }

    /// The builds finished since the last call.
    pub(super) fn poll(&mut self, device: &wgpu::Device) -> Vec<(Key, Result<Built, String>)> {
        let mut out = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = device;
            if let Some(pool) = &self.pool {
                while let Ok(d) = pool.done.try_recv() {
                    if self.pending.get(&d.key).is_some_and(|e| e.seq == d.seq) {
                        self.pending.remove(&d.key);
                        out.push((d.key, d.result));
                    }
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let settled: Vec<Key> = match &self.web {
                Some(web) => self.pending.iter().filter(|(_, e)| e.started && web.settled(&e.labels)).map(|(k, _)| *k).collect(),
                None => Vec::new(),
            };
            for key in settled {
                if let Some(e) = self.pending.remove(&key) {
                    out.push((key, (e.make)(device)));
                }
            }
            self.start(device);
        }
        if let Some(w) = &mut self.wave {
            w.1 += out.len();
        }
        out
    }

    /// The finished wave of builds (its count, ms from its first build's start to now) once nothing is pending.
    pub(super) fn wave_done(&mut self) -> Option<(usize, f64)> {
        if !self.pending.is_empty() {
            return None;
        }
        let (at, n) = self.wave.take()?;
        Some((n, self.now() - at))
    }

    /// Starts the next builds' compiles while fewer than the browser's limit run.
    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, device: &wgpu::Device) {
        let Some(web) = &self.web else { return };
        let limit = web.inflight_limit();
        let mut running: usize = self.pending.values().filter(|e| e.started).map(|e| e.labels.len()).sum();
        while let Some(&key) = self.order.front() {
            let Some(e) = self.pending.get_mut(&key).filter(|e| !e.started) else {
                self.order.pop_front();
                continue;
            };
            if limit > 0 && running > 0 && running + e.labels.len() > limit {
                break;
            }
            self.order.pop_front();
            web.prime_ext(true);
            // the stand-ins dropped
            let _ = (e.make)(device);
            web.prime_ext(false);
            e.started = true;
            running += e.labels.len();
        }
    }
}

impl Drop for Compiler {
    fn drop(&mut self) {
        let keys: Vec<Key> = self.pending.keys().copied().collect();
        for key in keys {
            self.cancel(key);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Job {
    key: Key,
    seq: u64,
    cancel: Arc<AtomicBool>,
    make: Make,
}

#[cfg(not(target_arch = "wasm32"))]
struct Done {
    key: Key,
    seq: u64,
    result: Result<Built, String>,
}

/// Worker threads taking builds in order; they end with the pool.
#[cfg(not(target_arch = "wasm32"))]
struct Pool {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Done>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Pool {
    fn new(device: &wgpu::Device) -> Option<Pool> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let (finished, done) = mpsc::channel::<Done>();
        let queue = Arc::new(Mutex::new(queue));
        // half the cores, at most 4: the frame thread keeps its own
        let n = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
        let mut started = 0;
        for k in 0..n {
            let (queue, finished, device) = (queue.clone(), finished.clone(), device.clone());
            let spawned = std::thread::Builder::new().name(format!("ext pipelines {k}")).spawn(move || loop {
                let job = match queue.lock() {
                    Ok(q) => q.recv(),
                    Err(_) => return,
                };
                let Ok(job) = job else { return };
                if job.cancel.load(Ordering::Relaxed) {
                    continue;
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (job.make)(&device))).unwrap_or_else(|_| Err("its build panicked".into()));
                if finished.send(Done { key: job.key, seq: job.seq, result }).is_err() {
                    return;
                }
            });
            started += usize::from(spawned.is_ok());
        }
        (started > 0).then_some(Pool { jobs, done })
    }
}
