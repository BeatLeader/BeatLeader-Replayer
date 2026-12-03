// Versions the page's same-origin module / wasm / stylesheet URLs for a deploy: every relative reference gets
// `?v=<version>`, so a browser that kept an older copy of one module fetches the new one with the rest (Safari ran cached
// modulepreloads of older modules next to a new wasm: a black page, although every response was max-age=0,
// must-revalidate). Rewrites the files in place; the deploy workflow runs it on its checkout after the builds.
//
//   node tools/version_modules.mjs <web dir> <version>
//
// Rewritten: quoted relative paths in <web dir>/*.html, <web dir>/*.js and every *.js under its pkg* folders, and
// wasm-bindgen's bare `new URL('name_bg.wasm', import.meta.url)`. Then a scan fails the run (exit 1) on any relative
// .js / .mjs / .wasm reference left without the version.
import fs from 'fs';
import path from 'path';

const [dir, version] = process.argv.slice(2);
if (!dir || !version || !/^[0-9A-Za-z._-]+$/.test(version)) {
	console.error('usage: node tools/version_modules.mjs <web dir> <version: [0-9A-Za-z._-]+>');
	process.exit(2);
}
const q = `?v=${version}`;

const files = [];
for (const name of fs.readdirSync(dir)) {
	const p = path.join(dir, name);
	const st = fs.statSync(p);
	if (st.isFile() && /\.(html|m?js)$/.test(name)) files.push(p);
	if (st.isDirectory() && /^pkg/.test(name)) walk(p);
}
function walk(d) {
	for (const name of fs.readdirSync(d)) {
		const p = path.join(d, name);
		const st = fs.statSync(p);
		if (st.isDirectory()) walk(p);
		else if (/\.m?js$/.test(name)) files.push(p);
	}
}

// a quoted relative path to a module, a wasm or (in HTML) a stylesheet, not versioned yet
const RELATIVE = /(['"])(\.{1,2}\/[^'"\s?#]*?\.(?:m?js|wasm|css))\1/g;
// wasm-bindgen's default wasm path, and any bare file name resolved against the module's own URL
const BARE_META = /new URL\((['"])([^'"\s?#:/.][^'"\s?#:]*\.(?:m?js|wasm))\1(\s*,\s*import\.meta\.url\s*\))/g;

// An object key (`{"./x.js": ...` / `, "./x.js": ...`): wasm-bindgen's import object names the wasm's import modules
// ("./bsr_web_bg.js", "./snippets/.../inline0.js"), which must match the names compiled into the wasm: not URLs.
function objectKey(text, offset, length) {
	const before = text.slice(Math.max(0, offset - 200), offset).trimEnd();
	const after = text.slice(offset + length, offset + length + 50).trimStart();
	return after.startsWith(':') && (before.endsWith('{') || before.endsWith(','));
}

// a second run on the same files would keep the first version (versioned references are skipped): it fails instead
const earlier = files.filter(f => /\.(?:m?js|wasm|css)\?v=/.test(fs.readFileSync(f, 'utf8')));
if (earlier.length) {
	console.error(`version_modules: already versioned (run it on unversioned files, a fresh checkout): ${earlier.map(f => path.relative(dir, f)).join(', ')}`);
	process.exit(1);
}

let changed = 0;
let refs = 0;
for (const f of files) {
	const text = fs.readFileSync(f, 'utf8');
	let out = text.replace(RELATIVE, (m, quote, p, offset) => {
		if (objectKey(text, offset, m.length)) return m;
		refs++;
		return quote + p + q + quote;
	});
	out = out.replace(BARE_META, (m, quote, p, tail) => {
		refs++;
		return 'new URL(' + quote + p + q + quote + tail;
	});
	if (out !== text) {
		fs.writeFileSync(f, out);
		changed++;
	}
}

// The script with its comments blanked (newlines kept); regular expression literals are taken as code.
function codeOnly(text) {
	let out = '';
	let i = 0;
	let quote = null;
	while (i < text.length) {
		const c = text[i];
		const n = text[i + 1];
		if (quote) {
			out += c;
			if (c === '\\') {
				out += n || '';
				i += 2;
				continue;
			}
			if (c === quote || (c === '\n' && quote !== '`')) quote = null;
			i++;
		} else if (c === '/' && n === '/') {
			while (i < text.length && text[i] !== '\n') i++;
		} else if (c === '/' && n === '*') {
			const end = text.indexOf('*/', i + 2);
			const stop = end < 0 ? text.length : end + 2;
			out += text.slice(i, stop).replace(/[^\n]/g, ' ');
			i = stop;
		} else {
			if (c === "'" || c === '"' || c === '`') quote = c;
			out += c;
			i++;
		}
	}
	return out;
}

const problems = [];
const UNVERSIONED = /(['"`])(\.{0,2}\/?[^'"`\s?#:]*?\.(?:m?js|wasm))\1/g;
for (const f of files) {
	const raw = fs.readFileSync(f, 'utf8');
	const code = f.endsWith('.html') ? raw : codeOnly(raw);
	// offsets of the import object's keys
	const keys = new Set();
	for (const m of code.matchAll(UNVERSIONED)) {
		if (objectKey(code, m.index, m[0].length)) keys.add(m.index);
	}
	let at = 0;
	code.split('\n').forEach((line, i) => {
		const lineAt = at;
		at += line.length + 1;
		const where = `${path.relative(dir, f)}:${i + 1}`;
		for (const m of line.matchAll(UNVERSIONED)) {
			if (keys.has(lineAt + m.index)) continue;
			const p = m[2];
			// absolute URLs and bare names (those count only in new URL(..., import.meta.url) and imports, below)
			if (/^[a-z]+:/i.test(p) || !p.includes('/')) continue;
			if (/^\.{1,2}\//.test(p)) problems.push(`${where}: unversioned ${p}`);
		}
		for (const m of line.matchAll(/new URL\((['"`])([^'"`]*\.(?:m?js|wasm))\1\s*,\s*import\.meta\.url/g)) {
			if (!m[2].includes('?v=')) problems.push(`${where}: unversioned new URL(${m[2]}, import.meta.url)`);
		}
		for (const m of line.matchAll(/\b(?:from|import)\s*\(?\s*(['"`])([^'"`]+)\1/g)) {
			const p = m[2];
			if (/^[a-z]+:/i.test(p) || !/\.(m?js|wasm)$/.test(p)) continue;
			if (!p.includes('?v=')) problems.push(`${where}: unversioned import of ${p}`);
		}
		if (/\bimport\(\s*`/.test(line) || /\bimport\(\s*[A-Za-z_$]/.test(line)) problems.push(`${where}: import() of a computed specifier: ${line.trim().slice(0, 120)}`);
		for (const m of line.matchAll(/`[^`]*\.(?:m?js|wasm)[`'"?#\s]/g)) {
			if (!m[0].includes('?v=')) problems.push(`${where}: a template literal names a module: ${m[0].slice(0, 80)}`);
		}
	});
}
console.log(`version_modules: ${refs} references versioned with ${q} in ${changed} of ${files.length} files`);
if (problems.length) {
	console.error(`version_modules: ${problems.length} unversioned module / wasm references:`);
	for (const p of problems) console.error('  ' + p);
	process.exit(1);
}
