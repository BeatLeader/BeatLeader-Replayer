//! A module's load compiles for seconds in D3D12's FXC or Metal's first compile, and Chrome
//! compiles a synchronous `createRenderPipeline` inline in the GPU process, every frame waiting
//! behind it.

use std::collections::HashMap;
#[cfg(target_arch = "wasm32")]
use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{mpsc, Arc, Mutex, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Render(u32),
    Compute(u32),
}

pub(super) enum Built {
    Render(super::Pipeline),
    Compute(wgpu::ComputePipeline),
}

/// Natively on a worker thread; on the page twice: the first call starts the browser's compile, the
/// second takes the compiled pipeline by its labels.
#[cfg(not(target_arch = "wasm32"))]
pub(super) type Make = Box<dyn Fn(&wgpu::Device) -> Result<Built, String> + Send>;
#[cfg(target_arch = "wasm32")]
pub(super) type Make = Box<dyn Fn(&wgpu::Device) -> Result<Built, String>>;

struct Entry {
    /// A worker's result for an older build of the key is dropped.
    #[cfg(not(target_arch = "wasm32"))]
    seq: u64,
    /// Its job is skipped once the entry is gone (cancelled, or the compiler dropped).
    #[cfg(not(target_arch = "wasm32"))]
    _wanted: Arc<()>,
    #[cfg(target_arch = "wasm32")]
    make: Make,
    /// async_pipelines.rs's keys (a compute pipeline's `compute:`).
    #[cfg(target_arch = "wasm32")]
    labels: Vec<String>,
    #[cfg(target_arch = "wasm32")]
    started: bool,
}

pub(super) struct Compiler {
    pending: HashMap<Key, Entry>,
    #[cfg(not(target_arch = "wasm32"))]
    next: u64,
    /// (first build's start in ms, how many finished)
    wave: Option<(f64, usize)>,
    #[cfg(not(target_arch = "wasm32"))]
    epoch: std::time::Instant,
    #[cfg(not(target_arch = "wasm32"))]
    pool: Option<Pool>,
    #[cfg(not(target_arch = "wasm32"))]
    no_threads: bool,
    #[cfg(target_arch = "wasm32")]
    web: Option<crate::async_pipelines::AsyncPipelines>,
    /// The browser's compiles run a few at a time.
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

    pub(super) fn pending(&self) -> usize {
        self.pending.len()
    }

    fn now(&self) -> f64 {
        #[cfg(not(target_arch = "wasm32"))]
        return self.epoch.elapsed().as_secs_f64() * 1000.0;
        #[cfg(target_arch = "wasm32")]
        return self.web.as_ref().map_or(0.0, |w| w.now_ms());
    }

    /// At once when `now` or when there is nowhere else to build it; else None and [`Self::poll`]
    /// gives the result.
    pub(super) fn build(
        &mut self,
        device: &wgpu::Device,
        key: Key,
        labels: Vec<String>,
        make: Make,
        now: bool,
    ) -> Option<Result<Built, String>> {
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
            let Some(pool) = &self.pool else {
                return Some(make(device));
            };
            let wanted = Arc::new(());
            if let Err(mpsc::SendError(job)) = pool.jobs.send(Job {
                key,
                seq,
                wanted: Arc::downgrade(&wanted),
                make,
            }) {
                return Some((job.make)(device));
            }
            self.pending.insert(
                key,
                Entry {
                    seq,
                    _wanted: wanted,
                },
            );
        }
        #[cfg(target_arch = "wasm32")]
        {
            if self.web.is_none() {
                return Some(make(device));
            }
            self.pending.insert(
                key,
                Entry {
                    make,
                    labels,
                    started: false,
                },
            );
            self.order.push_back(key);
        }
        let at = self.now();
        self.wave.get_or_insert((at, 0));
        #[cfg(target_arch = "wasm32")]
        self.start(device);
        None
    }

    pub(super) fn cancel(&mut self, key: Key) {
        let Some(e) = self.pending.remove(&key) else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        drop(e);
        #[cfg(target_arch = "wasm32")]
        if let (true, Some(web)) = (e.started, &self.web) {
            web.drop_labels(&e.labels);
        }
    }

    /// Every pending build cancelled: the page's started compiles are no longer wanted (natively, dropping the
    /// compiler does it).
    pub(super) fn cancel_all(&mut self) {
        let keys: Vec<Key> = self.pending.keys().copied().collect();
        for key in keys {
            self.cancel(key);
        }
    }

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
                Some(web) => self
                    .pending
                    .iter()
                    .filter(|(_, e)| e.started && web.settled(&e.labels))
                    .map(|(k, _)| *k)
                    .collect(),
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

    /// (count, ms from the first build's start to now) once nothing is pending.
    pub(super) fn wave_done(&mut self) -> Option<(usize, f64)> {
        if !self.pending.is_empty() {
            return None;
        }
        let (at, n) = self.wave.take()?;
        Some((n, self.now() - at))
    }

    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, device: &wgpu::Device) {
        let Some(web) = &self.web else { return };
        let limit = web.inflight_limit();
        let mut running: usize = self
            .pending
            .values()
            .filter(|e| e.started)
            .map(|e| e.labels.len())
            .sum();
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
            let _ = (e.make)(device);
            web.prime_ext(false);
            e.started = true;
            running += e.labels.len();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Job {
    key: Key,
    seq: u64,
    wanted: Weak<()>,
    make: Make,
}

#[cfg(not(target_arch = "wasm32"))]
struct Done {
    key: Key,
    seq: u64,
    result: Result<Built, String>,
}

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
        let mut started = 0;
        for k in 0..Pool::workers() {
            let (queue, finished, device) = (queue.clone(), finished.clone(), device.clone());
            let spawned = std::thread::Builder::new()
                .name(format!("ext pipelines {k}"))
                .spawn(move || loop {
                    let job = match queue.lock() {
                        Ok(q) => q.recv(),
                        Err(_) => return,
                    };
                    let Ok(job) = job else { return };
                    if job.wanted.strong_count() == 0 {
                        continue;
                    }
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        (job.make)(&device)
                    }))
                    .unwrap_or_else(|_| Err("its build panicked".into()));
                    if finished
                        .send(Done {
                            key: job.key,
                            seq: job.seq,
                            result,
                        })
                        .is_err()
                    {
                        return;
                    }
                });
            started += usize::from(spawned.is_ok());
        }
        (started > 0).then_some(Pool { jobs, done })
    }

    /// Half the cores, at most 4: the frame thread keeps its own.
    fn workers() -> usize {
        std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use super::{Compiler, Key, Make, Pool};

    /// Builds held until the gate opens; the keys whose build started and ran.
    #[derive(Default)]
    struct Gate {
        open: Mutex<bool>,
        opened: Condvar,
        started: Mutex<Vec<u32>>,
        ran: Mutex<Vec<u32>>,
    }

    impl Gate {
        fn job(self: &Arc<Gate>, k: u32) -> Make {
            let gate = self.clone();
            Box::new(move |_| {
                gate.started.lock().unwrap().push(k);
                let mut open = gate.open.lock().unwrap();
                while !*open {
                    open = gate.opened.wait(open).unwrap();
                }
                drop(open);
                gate.ran.lock().unwrap().push(k);
                Err(format!("build {k}"))
            })
        }

        fn open(&self) {
            *self.open.lock().unwrap() = true;
            self.opened.notify_all();
        }

        fn sorted(list: &Mutex<Vec<u32>>) -> Vec<u32> {
            let mut list = list.lock().unwrap().clone();
            list.sort_unstable();
            list
        }
    }

    fn wait_until(mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(20), "timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Every worker held in a build, `workers + 2` more queued.
    fn held(device: &wgpu::Device) -> (Compiler, Arc<Gate>, u32) {
        let workers = Pool::workers() as u32;
        let gate = Arc::new(Gate::default());
        let mut compiler = Compiler::new(device);
        for k in 0..2 * workers + 2 {
            let built = compiler.build(device, Key::Render(k), Vec::new(), gate.job(k), false);
            assert!(built.is_none(), "build {k} ran at once");
        }
        wait_until(|| gate.started.lock().unwrap().len() == workers as usize);
        (compiler, gate, workers)
    }

    #[test]
    fn cancelled_and_dropped_builds_are_skipped() {
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
            crate::gpu::instance(),
            None,
            crate::gpu::LimitsChoice::SpecDefault,
        )) else {
            eprintln!("no adapter: skipped");
            return;
        };
        let device = &gpu.device;

        // a running build and a queued one cancelled: the running one finishes unanswered, the queued one never runs
        let (mut compiler, gate, workers) = held(device);
        compiler.cancel(Key::Render(0));
        compiler.cancel(Key::Render(workers));
        gate.open();
        let mut answered = Vec::new();
        wait_until(|| {
            answered.extend(compiler.poll(device).into_iter().map(|(key, _)| key));
            compiler.pending() == 0
        });
        let all = 0..2 * workers + 2;
        let expected: Vec<Key> = all
            .clone()
            .filter(|&k| k != 0 && k != workers)
            .map(Key::Render)
            .collect();
        answered.sort_by_key(|key| match key {
            Key::Render(k) | Key::Compute(k) => *k,
        });
        assert_eq!(answered, expected);
        wait_until(|| gate.ran.lock().unwrap().len() == all.len() - 1);
        let ran: Vec<u32> = all.clone().filter(|&k| k != workers).collect();
        assert_eq!(Gate::sorted(&gate.ran), ran);

        // the compiler dropped: the running builds finish, the queued ones never start
        let (compiler, gate, workers) = held(device);
        drop(compiler);
        gate.open();
        wait_until(|| gate.ran.lock().unwrap().len() == workers as usize);
        std::thread::sleep(Duration::from_millis(200));
        let first: Vec<u32> = (0..workers).collect();
        assert_eq!(Gate::sorted(&gate.started), first);
        assert_eq!(Gate::sorted(&gate.ran), first);
    }
}
