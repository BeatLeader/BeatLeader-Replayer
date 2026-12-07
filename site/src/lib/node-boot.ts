// Tests in node: the boot package's wasm from its file (the page's head requests it). Import this before the page's modules.
import fs from "node:fs";

(globalThis as { __bsrBootWasm?: Uint8Array }).__bsrBootWasm = fs.readFileSync(
  new URL("../app/pkg-boot/bsr_boot_web_bg.wasm", import.meta.url),
);
