#[derive(Clone, Copy)]
pub struct Hooks {
    pub now_ms: fn() -> f64,
    pub random: fn() -> f64,
    pub warn: fn(&str),
}

impl Default for Hooks {
    fn default() -> Hooks {
        default_hooks()
    }
}

pub(crate) static HOOKS: std::sync::OnceLock<Hooks> = std::sync::OnceLock::new();

pub(crate) fn set_hooks(hooks: Hooks) {
    let _ = HOOKS.set(hooks);
}

pub(crate) fn hooks() -> &'static Hooks {
    HOOKS.get_or_init(default_hooks)
}

pub(crate) fn now_ms() -> f64 {
    (hooks().now_ms)()
}

pub(crate) fn random() -> f64 {
    (hooks().random)()
}

pub(crate) fn warn(message: &str) {
    (hooks().warn)(message)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn default_hooks() -> Hooks {
    use std::sync::atomic::{AtomicU64, Ordering};
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    static STATE: AtomicU64 = AtomicU64::new(0);
    fn now() -> f64 {
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
            * 1000.0
    }
    fn rand() -> f64 {
        let mut x = STATE.load(Ordering::Relaxed);
        if x == 0 {
            x = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9e37_79b9_7f4a_7c15, |d| d.as_nanos() as u64)
                | 1;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        STATE.store(x, Ordering::Relaxed);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
    fn warn(message: &str) {
        eprintln!("{message}");
    }
    Hooks {
        now_ms: now,
        random: rand,
        warn,
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn default_hooks() -> Hooks {
    fn now() -> f64 {
        0.0
    }
    fn rand() -> f64 {
        0.5
    }
    fn warn(_: &str) {}
    Hooks {
        now_ms: now,
        random: rand,
        warn,
    }
}

pub(crate) struct Clock {
    pub(crate) start: f64,
    pub(crate) last: std::cell::Cell<f64>,
}

impl Clock {
    pub(crate) fn new() -> Clock {
        let now = now_ms();
        Clock {
            start: now,
            last: std::cell::Cell::new(now),
        }
    }

    pub(crate) fn elapsed(&self) -> f64 {
        now_ms() - self.start
    }

    pub(crate) fn lap(&self) -> f64 {
        let now = now_ms();
        now - self.last.replace(now)
    }
}
