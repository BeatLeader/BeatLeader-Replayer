// The page's startup logic, crates/bsr-shell-core's query, settings and hosts: the boot package ./pkg-boot
// (crates/bsr-boot-web), instantiated here. app.html's head requested its wasm first, before the engine's
// (window.__bsrBootWasm); compositor.html's head likewise. Without that request (node tests set the wasm's bytes there
// instead) the package fetches its file. Every module of the startup that imports this waits for it: early.ts's
// requests, loader.ts's early paths and page/state.ts's settings. The server's render (the islands' first paint) must
// not import it (./volume.ts's keys are apart for it).
import init from './pkg-boot/bsr_boot_web.js';

await init({module_or_path: (globalThis as {__bsrBootWasm?: Promise<Response> | BufferSource}).__bsrBootWasm});

export * from './pkg-boot/bsr_boot_web.js';
