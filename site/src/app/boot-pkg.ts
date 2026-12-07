// The boot package (crates/bsr-boot-web), its wasm requested by the page's head first; the server's render must not import it.
import init from "./pkg-boot/bsr_boot_web.js";

await init({
  module_or_path: (
    globalThis as { __bsrBootWasm?: Promise<Response> | BufferSource }
  ).__bsrBootWasm,
});

export * from "./pkg-boot/bsr_boot_web.js";
