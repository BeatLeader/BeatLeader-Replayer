// The boot package (site/src/app/pkg-boot) for node: its wasm's bytes where site/src/app/boot-pkg.ts takes the page's head
// request, so the page's modules that import it instantiate it from the file. Import this before them (a modules folder
// of another copy: bootFrom(folder) first).
import fs from 'node:fs';
import path from 'node:path';

export function bootFrom(app) {
	globalThis.__bsrBootWasm = fs.readFileSync(path.join(app, 'pkg-boot', 'bsr_boot_web_bg.wasm'));
}

// the modules folder (the one holding the packages) of a module in it or in one of its subfolders
export function appFolderOf(file) {
	let dir = path.dirname(file);
	while (!fs.existsSync(path.join(dir, 'pkg-boot')) && path.dirname(dir) !== dir) dir = path.dirname(dir);
	return dir;
}

bootFrom(path.join(import.meta.dirname, '..', 'site', 'src', 'app'));
