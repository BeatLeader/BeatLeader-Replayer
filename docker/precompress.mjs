// The build's text and wasm files next to a .br (quality 11) and a .gz (level 9) copy, for nginx's brotli_static and
// gzip_static: the image compresses once at its build, at levels too slow to run per request. A copy that saves under
// 4% is left out and the file goes as is (or compressed on the fly).
//   node docker/precompress.mjs <build dir>
import { readdir, readFile, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { brotliCompress, constants, gzip } from "node:zlib";
import { promisify } from "node:util";

const brotli = promisify(brotliCompress);
const gzipped = promisify(gzip);
const EXTENSIONS = /\.(?:wasm|js|mjs|css|json|svg|html|txt|xml|webmanifest|map)$/i;
const MIN_BYTES = 1024;
const KEEP_RATIO = 0.96;

async function* files(dir) {
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) yield* files(path);
    else if (entry.isFile() && EXTENSIONS.test(entry.name)) yield path;
  }
}

const root = process.argv[2];
if (!root) throw new Error("usage: node docker/precompress.mjs <build dir>");
let before = 0;
let afterBrotli = 0;
let count = 0;
const jobs = [];
for await (const path of files(root)) {
  if ((await stat(path)).size < MIN_BYTES) continue;
  jobs.push(
    (async () => {
      const bytes = await readFile(path);
      const [br, gz] = await Promise.all([
        brotli(bytes, {
          params: {
            [constants.BROTLI_PARAM_QUALITY]: 11,
            [constants.BROTLI_PARAM_LGWIN]: 24,
            [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length,
          },
        }),
        gzipped(bytes, { level: 9 }),
      ]);
      before += bytes.length;
      afterBrotli += Math.min(br.length, bytes.length);
      count++;
      if (br.length < bytes.length * KEEP_RATIO) await writeFile(path + ".br", br);
      if (gz.length < bytes.length * KEEP_RATIO) await writeFile(path + ".gz", gz);
    })(),
  );
}
await Promise.all(jobs);
const mb = (n) => (n / 1048576).toFixed(1);
console.log(`precompress: ${count} files, ${mb(before)} MB, ${mb(afterBrotli)} MB as brotli`);
