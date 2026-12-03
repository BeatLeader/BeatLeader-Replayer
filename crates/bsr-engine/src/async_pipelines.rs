//! Render pipelines compiled off the browser's GPU main thread (wasm32 on WebGPU only).
//!
//! Chrome compiles a `createRenderPipeline` inline in the GPU process's command stream, so every later command (the
//! frame's submit and present included) waits behind it; `createRenderPipelineAsync` compiles on Dawn's worker threads.
//! wgpu only calls the synchronous method, so the device's `createRenderPipeline` (and the compute variant) is wrapped:
//! - while `prime` is on, a call starts the asynchronous compile of wgpu's own descriptor and returns an unused stand-in;
//! - a later call with the same label, once that compile resolved, returns the compiled pipeline (identical pixels);
//!   a rejected or unprimed label takes the synchronous path.
//!
//! The Vivify renderer's own compiles ([`AsyncPipelines::prime_own`]) may finish after its load: their labels come
//! from [`AsyncPipelines::take_resolved`]; a label created synchronously while its compile still ran drops the late
//! result. Chrome starves the page with every compile at once (limit 4); Firefox runs every device call in turn in its
//! GPU process, an asynchronous compile included, so there the load waits for its pipelines ([`AsyncPipelines::serial`]).
//! An extension module's compiles ([`AsyncPipelines::prime_ext`]) are polled by label (ext/compile.rs).

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
export function bsr_async_install(device) {
    // diagnostics A/B switch: keeps the synchronous path
    if (globalThis.__bsrSyncPipelines) return false;
    if (device.__bsrAsync) return true;
    const proto = Object.getPrototypeOf(device);
    if (typeof proto.createRenderPipelineAsync !== 'function') return false;
    const sync = proto.createRenderPipeline;
    // own: compiles primed by the Vivify renderer (counted apart: an environment load waits only for its own);
    // ext: an extension module's (not counted, polled by label); gen: bumped by a new Vivify load, dropping the older
    // own results; discard: labels created synchronously while their compile ran
    const st = {prime: false, own: false, ext: false, gen: 0, pending: 0, ownPending: 0, ready: new Map(), failed: [], ownFailed: [], inflight: new Set(), ownReady: new Set(), resolved: [], discard: new Set(), rejected: new Set()};
    device.__bsrAsync = st;
    const start = (label, promise) => {
        const own = st.own;
        const ext = st.ext;
        const gen = st.gen;
        if (own) st.ownPending++;
        else if (!ext) st.pending++;
        st.inflight.add(label);
        const settle = () => {
            if (own) {
                if (gen === st.gen) st.ownPending--;
            } else if (!ext) st.pending--;
            st.inflight.delete(label);
        };
        promise.then(
            p => {
                settle();
                if (st.discard.delete(label) || (own && gen !== st.gen)) return;
                st.ready.set(label, p);
                if (own) {
                    st.resolved.push(label);
                    st.ownReady.add(label);
                }
            },
            e => {
                settle();
                st.discard.delete(label);
                // on the console too: Safari leaves no other trace of a GPUPipelineError
                console.error('[bsr] asynchronous pipeline compile failed:', label, (e && e.reason) || '', (e && e.message) || String(e));
                st.rejected.add(label);
                if (ext || (own && gen !== st.gen)) return;
                (own ? st.ownFailed : st.failed).push(label + ': ' + ((e && e.message) || e));
            });
        return {};
    };
    const retried = label => {
        if (st.rejected.delete(label)) console.warn('[bsr] creating synchronously after its asynchronous compile failed:', label);
    };
    const take = label => {
        const p = st.ready.get(label);
        if (p !== undefined) {
            st.ready.delete(label);
            st.ownReady.delete(label);
            return p;
        }
        if (st.inflight.has(label)) st.discard.add(label);
        return undefined;
    };
    device.createRenderPipeline = function (desc) {
        const label = desc.label || '';
        if (st.prime) return start(label, proto.createRenderPipelineAsync.call(this, desc));
        const p = take(label);
        if (p !== undefined) return p;
        retried(label);
        return sync.call(this, desc);
    };
    const syncCompute = proto.createComputePipeline;
    if (typeof proto.createComputePipelineAsync === 'function') {
        device.createComputePipeline = function (desc) {
            const label = 'compute:' + (desc.label || '');
            if (st.prime) return start(label, proto.createComputePipelineAsync.call(this, desc));
            const p = take(label);
            if (p !== undefined) return p;
            retried(label);
            return syncCompute.call(this, desc);
        };
    }
    return true;
}
export function bsr_async_prime(device, on) { device.__bsrAsync.prime = on; }
export function bsr_async_prime_own(device, on) { device.__bsrAsync.prime = on; device.__bsrAsync.own = on; }
export function bsr_async_prime_ext(device, on) { device.__bsrAsync.prime = on; device.__bsrAsync.ext = on; }
// every label's compile has resolved or failed ('\n'-separated labels)
export function bsr_async_settled(device, labels) {
    const st = device.__bsrAsync;
    return labels.split('\n').every(l => !st.inflight.has(l));
}
// the labels' compiles no longer wanted: a resolved one dropped, a running one discarded when it resolves
export function bsr_async_drop(device, labels) {
    const st = device.__bsrAsync;
    for (const l of labels.split('\n')) {
        if (!st.ready.delete(l) && st.inflight.has(l)) st.discard.add(l);
        st.rejected.delete(l);
    }
}
export function bsr_async_pending(device) { return device.__bsrAsync.pending; }
export function bsr_async_own_pending(device) { return device.__bsrAsync.ownPending; }
export function bsr_async_failures(device) {
    const f = device.__bsrAsync.failed;
    device.__bsrAsync.failed = [];
    return f.join('\n');
}
export function bsr_async_own_failures(device) {
    const f = device.__bsrAsync.ownFailed;
    device.__bsrAsync.ownFailed = [];
    return f.join('\n');
}
export function bsr_async_take_resolved(device) {
    const r = device.__bsrAsync.resolved;
    device.__bsrAsync.resolved = [];
    return r.join('\n');
}
export function bsr_async_forget_own(device) {
    const st = device.__bsrAsync;
    for (const l of st.ownReady) st.ready.delete(l);
    st.ownReady.clear();
    st.gen++;
    st.ownPending = 0;
    st.resolved = [];
    st.ownFailed = [];
}
// Firefox runs device calls in turn in its GPU process: a frame waits behind the compiles sent before it
const firefox = () => typeof navigator !== 'undefined' && /\bFirefox\//.test(navigator.userAgent || '');
// background compiles at once (0: no limit); __bsrPipelineInflight is a diagnostics override
export function bsr_async_inflight_limit() {
    const o = globalThis.__bsrPipelineInflight;
    if (typeof o === 'number' && o >= 0) return o;
    return firefox() ? 1 : 4;
}
export function bsr_async_serial() {
    const o = globalThis.__bsrPipelineSerial;
    if (typeof o === 'boolean') return o;
    return firefox();
}
export function bsr_async_now() { return performance.now(); }
"#)]
    extern "C" {
        pub fn bsr_async_install(device: &JsValue) -> bool;
        pub fn bsr_async_prime(device: &JsValue, on: bool);
        pub fn bsr_async_prime_own(device: &JsValue, on: bool);
        pub fn bsr_async_prime_ext(device: &JsValue, on: bool);
        pub fn bsr_async_settled(device: &JsValue, labels: &str) -> bool;
        pub fn bsr_async_drop(device: &JsValue, labels: &str);
        pub fn bsr_async_pending(device: &JsValue) -> u32;
        pub fn bsr_async_own_pending(device: &JsValue) -> u32;
        pub fn bsr_async_failures(device: &JsValue) -> String;
        pub fn bsr_async_own_failures(device: &JsValue) -> String;
        pub fn bsr_async_take_resolved(device: &JsValue) -> String;
        pub fn bsr_async_forget_own(device: &JsValue);
        pub fn bsr_async_inflight_limit() -> u32;
        pub fn bsr_async_serial() -> bool;
        pub fn bsr_async_now() -> f64;
    }
}

/// The wrapped device. `None` natively, without `createRenderPipelineAsync`, or with the page's
/// `globalThis.__bsrSyncPipelines`: pipelines are then created synchronously.
#[derive(Clone)]
pub struct AsyncPipelines {
    #[cfg(target_arch = "wasm32")]
    device: wasm_bindgen::JsValue,
}

impl AsyncPipelines {
    #[cfg(target_arch = "wasm32")]
    pub fn new(device: &wgpu::Device) -> Option<AsyncPipelines> {
        let js: &wasm_bindgen::JsValue = device.as_webgpu()?.as_ref();
        web::bsr_async_install(js).then(|| AsyncPipelines { device: js.clone() })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(_device: &wgpu::Device) -> Option<AsyncPipelines> {
        None
    }

    /// While on, `device.create_render_pipeline` starts the asynchronous compile and returns a stand-in.
    pub fn prime(&self, on: bool) {
        #[cfg(target_arch = "wasm32")]
        web::bsr_async_prime(&self.device, on);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = on;
    }

    pub fn pending(&self) -> u32 {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_pending(&self.device);
        #[cfg(not(target_arch = "wasm32"))]
        0
    }

    /// The rejected compiles since the last call (`label: message` lines); they take the synchronous path, which
    /// reports the error as wgpu does.
    pub fn take_failures(&self) -> String {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_failures(&self.device);
        #[cfg(not(target_arch = "wasm32"))]
        String::new()
    }

    /// [`Self::prime`] for the Vivify renderer's own compiles: not counted by [`Self::pending`].
    pub fn prime_own(&self, on: bool) {
        #[cfg(target_arch = "wasm32")]
        web::bsr_async_prime_own(&self.device, on);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = on;
    }

    pub fn own_pending(&self) -> u32 {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_own_pending(&self.device);
        #[cfg(not(target_arch = "wasm32"))]
        0
    }

    pub fn take_own_failures(&self) -> String {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_own_failures(&self.device);
        #[cfg(not(target_arch = "wasm32"))]
        String::new()
    }

    /// The own compiles' labels resolved since the last call (compute pipelines' start with `compute:`).
    pub fn take_resolved(&self) -> Vec<String> {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_take_resolved(&self.device).lines().map(str::to_string).collect();
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    /// [`Self::prime`] for an extension module's compiles: not counted, polled by label ([`Self::settled`]).
    pub fn prime_ext(&self, on: bool) {
        #[cfg(target_arch = "wasm32")]
        web::bsr_async_prime_ext(&self.device, on);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = on;
    }

    /// Every label's compile resolved or failed: creating them now takes the compiled pipelines (or reports the error).
    pub fn settled(&self, labels: &[String]) -> bool {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_settled(&self.device, &labels.join("\n"));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = labels;
            true
        }
    }

    /// The labels' compiles no longer wanted.
    pub fn drop_labels(&self, labels: &[String]) {
        #[cfg(target_arch = "wasm32")]
        web::bsr_async_drop(&self.device, &labels.join("\n"));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = labels;
    }

    /// Drops an earlier Vivify renderer's own compiles, finished or running.
    pub fn forget_own(&self) {
        #[cfg(target_arch = "wasm32")]
        web::bsr_async_forget_own(&self.device);
    }

    /// How many background compiles may run at once (0: no limit).
    pub fn inflight_limit(&self) -> usize {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_inflight_limit() as usize;
        #[cfg(not(target_arch = "wasm32"))]
        0
    }

    /// A running compile holds up the page's frames (Firefox): nothing compiles in the background.
    pub fn serial(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_serial();
        #[cfg(not(target_arch = "wasm32"))]
        false
    }

    /// `performance.now()` (0 natively).
    pub fn now_ms(&self) -> f64 {
        #[cfg(target_arch = "wasm32")]
        return web::bsr_async_now();
        #[cfg(not(target_arch = "wasm32"))]
        0.0
    }
}
