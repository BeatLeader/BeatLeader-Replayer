// Tests in node: the boot package's wasm from its file where src/app/boot-pkg.ts takes the page's head request (a built
// bundle's copy of the package too). Import this before the page's modules.
import fs from 'node:fs';

(globalThis as {__bsrBootWasm?: Uint8Array}).__bsrBootWasm = fs.readFileSync(new URL('../app/pkg-boot/bsr_boot_web_bg.wasm', import.meta.url));
