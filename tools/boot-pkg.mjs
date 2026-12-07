// The boot package (site/src/app/pkg-boot) for node: its wasm's bytes where site/src/app/boot-pkg.ts takes the page's head
// request, so the page's modules that import it instantiate it from the file. Import this before them (a modules folder
// of another copy: bootFrom(folder) first).
import fs from 'node:fs';
import path from 'node:path';

export function bootFrom(app) {
	globalThis.__bsrBootWasm = fs.readFileSync(path.join(app, 'pkg-boot', 'bsr_boot_web_bg.wasm'));
}

bootFrom(path.join(import.meta.dirname, '..', 'site', 'src', 'app'));
